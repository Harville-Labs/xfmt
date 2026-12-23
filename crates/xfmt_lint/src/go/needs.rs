use xfmt_format::go::{At, Id, Kind, List, Node, Token};

use super::{Call, Check, dropped, scopes::bit};

/// Functions of the language, none of which returns an error.
const BUILT_IN: &[&str] = &["clear", "copy", "delete", "panic", "recover"];

/// How far from an assignment to look for something that reads it.
const MOST_TOKENS: usize = 64;

/// Tells which declarations have something that only following their paths can judge. Most have
/// nothing like that, and following paths takes long.
#[derive(Default)]
pub(super) struct Needs {
    is_certain: bool,
    /// The names so far, a bit for each. Two names can share one, which only costs time.
    names: u128,
    /// The names that may have a type of the repository's own.
    typed: u128,
    /// The names that something gives another value.
    replaced: u128,
    /// The names that a declaration with `var` sets.
    unsure: u128,
    /// The names before each `=` and `:=`, and that operator.
    assignments: Vec<(List, At)>,
    /// A call that is a statement of its own.
    lone_call: Option<Id>,
    /// The names that `n++` changes, and how many of those are not the last part of a `for`.
    stepped: u128,
    steps: isize,
    has_function: bool,
}

/// What to look at when following the paths of a declaration.
#[derive(Clone, Copy)]
pub(super) struct Wanted {
    pub(super) declaration: Id,
    /// The names that may have a value that nothing reads, as bits.
    pub(super) names: u128,
    /// Whether a function is inside an expression.
    pub(super) has_function: bool,
}

impl Needs {
    pub(super) fn clear(&mut self) {
        let mut assignments = std::mem::take(&mut self.assignments);
        assignments.clear();
        *self = Self {
            assignments,
            ..Self::default()
        };
    }
}

fn end_of_statement(tokens: &[Token]) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::OpenParenthesis | Kind::OpenBracket | Kind::OpenBrace => depth += 1,
            Kind::CloseParenthesis | Kind::CloseBracket | Kind::CloseBrace => {
                depth = depth.checked_sub(1)?;
            }
            Kind::Newline | Kind::Semicolon | Kind::Colon if depth == 0 => return Some(index),
            _ => {}
        }
    }
    None
}

/// Whether what comes after this may not run right after what comes before it.
fn may_leave(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Func
            | Kind::OpenBrace
            | Kind::CloseBrace
            | Kind::Case
            | Kind::Default
            | Kind::Break
            | Kind::Continue
            | Kind::Goto
            | Kind::Fallthrough
            | Kind::Else
            | Kind::Var
            | Kind::Const
            | Kind::Type
    )
}

/// Whether a name before this can only be a value that is read.
fn shows_read(next: Kind) -> bool {
    matches!(
        next,
        Kind::NotEqual
            | Kind::Equal
            | Kind::Less
            | Kind::LessEqual
            | Kind::Greater
            | Kind::GreaterEqual
            | Kind::Plus
            | Kind::Minus
            | Kind::Star
            | Kind::Slash
            | Kind::Percent
            | Kind::And
            | Kind::Or
            | Kind::ShiftLeft
            | Kind::ShiftRight
            | Kind::AssignWith
            | Kind::Increment
            | Kind::Decrement
            | Kind::OpenBrace
            | Kind::OpenBracket
            | Kind::CloseBracket
            | Kind::Semicolon
            | Kind::LogicalAnd
            | Kind::LogicalOr
            | Kind::Dot
            | Kind::CloseParenthesis
            | Kind::Newline
    )
}

impl Check<'_> {
    pub(super) fn note_needs(&mut self, node: Node) {
        match node {
            Node::Step { target, .. } => {
                if let Some(name) = self.name(target) {
                    self.needs.steps += 1;
                    self.needs.stepped |= bit(name);
                }
            }
            Node::For {
                step: Some(step), ..
            } => {
                if let Node::Step { target, .. } = self.tree().node(step) {
                    self.needs.steps -= isize::from(self.name(target).is_some());
                }
            }
            Node::Expression(value) | Node::Defer(value) | Node::Go(value) => {
                self.needs.lone_call = Some(self.tree().bare(value));
            }
            Node::Field { names, of, .. } => {
                self.add_names(names, self.may_be_own_type(of));
            }
            Node::Values {
                names, of, values, ..
            } => {
                let added = self.add_names(names, of.is_none_or(|of| self.may_be_own_type(of)));
                self.needs.unsure |= if values.is_empty() { 0 } else { added };
            }
            Node::Assign {
                left,
                operator,
                right,
            } => self.note_assignment(left, operator, right),
            Node::Function { .. } => self.needs.has_function = true,
            _ => {}
        }
    }

    fn note_assignment(&mut self, left: List, operator: At, right: List) {
        let before = self.needs.names;
        let is_typed = self
            .items(right)
            .iter()
            .any(|&value| self.shows_type(value));
        let added = self.add_names(left, is_typed);
        if self.kind(operator) != Kind::Define || left.len() > 1 {
            self.needs.replaced |= before & added;
        }
        self.needs.assignments.push((left, operator));
    }

    /// Notes a call that could drop an error, if it is a statement of its own.
    pub(super) fn note_lone_call(&mut self, id: Id, call: &Call) {
        if self.needs.lone_call == Some(id) && !self.place.holds_test_code {
            self.needs.is_certain = self.needs.is_certain || self.is_own(call);
        }
    }

    /// What to look at in a declaration after all its nodes are noted, if there is anything.
    pub(super) fn wanted(&self, declaration: Id) -> Option<Wanted> {
        let needs = &self.needs;
        let stepped = if needs.steps > 0 { needs.stepped } else { 0 };
        let names = stepped | needs.replaced & self.unsure_names();
        (needs.is_certain || names != 0).then_some(Wanted {
            declaration,
            names,
            has_function: needs.has_function,
        })
    }

    /// The bits of the replaced names with a value that the next statements don't clearly read.
    fn unsure_names(&self) -> u128 {
        let mut unsure = self.needs.unsure;
        if self.needs.replaced == 0 {
            return unsure;
        }
        for &(names, operator) in &self.needs.assignments {
            for name in self.items(names).iter().filter_map(|&name| self.name(name)) {
                let is_open = bit(name) & self.needs.replaced & !unsure != 0;
                if is_open && !self.is_read_next(operator, name) {
                    unsure |= bit(name);
                }
            }
        }
        unsure
    }

    /// Notes these names, and returns their bits.
    fn add_names(&mut self, names: List, is_typed: bool) -> u128 {
        let names = self.items(names).iter().filter_map(|&name| self.name(name));
        let added = names.map(bit).fold(0, |bits, bit| bits | bit);
        self.needs.names |= added;
        self.needs.typed |= if is_typed { added } else { 0 };
        added
    }

    /// Whether the statements right after an assignment clearly read a name before anything else can
    /// happen to it, as in `if err != nil`.
    fn is_read_next(&self, operator: At, name: &str) -> bool {
        let tokens = &self.file.tokens()[operator.index() + 1..];
        let tokens = &tokens[..tokens.len().min(MOST_TOKENS)];
        let Some(end) = end_of_statement(tokens) else {
            return false;
        };
        let mut takes_values = false;
        for around in tokens[end..].windows(3) {
            let [before, token, next] = around else {
                return false;
            };
            let is_field = before.kind == Kind::Dot;
            match token.kind {
                Kind::Name if !is_field && self.is_named(token, name) => {
                    return shows_read(next.kind) || takes_values && next.kind == Kind::Comma;
                }
                Kind::Return | Kind::OpenParenthesis => takes_values = true,
                Kind::Newline | Kind::Semicolon => takes_values = false,
                kind if may_leave(kind) => return false,
                _ => {}
            }
        }
        false
    }

    fn is_named(&self, token: &Token, name: &str) -> bool {
        self.source.get(token.start as usize..token.end as usize) == Some(name)
    }

    /// Whether a type could be one that the repository declares, unlike `*testing.T`.
    fn may_be_own_type(&self, mut of: Id) -> bool {
        if let Node::Star(inner) = self.tree().node(of) {
            of = inner;
        }
        let Node::Selector { target, .. } = self.tree().node(of) else {
            return true;
        };
        let package = self.name(target).and_then(|name| self.names.package(name));
        package.is_some_and(|package| !dropped::is_standard(package))
    }

    /// Whether a value says which type it has, as `&T{}`, `new(T)` and `a.(T)` do.
    fn shows_type(&self, value: Id) -> bool {
        match self.tree().node(self.tree().bare(value)) {
            Node::Call { function, .. } => self.name(function) == Some("new"),
            node => matches!(
                node,
                Node::Composite { .. } | Node::Unary(_) | Node::Assertion { .. }
            ),
        }
    }

    /// Whether a call could be of the repository's own code, and return an error that matters.
    fn is_own(&self, call: &Call) -> bool {
        let is_clear = match call.target {
            None => !BUILT_IN.contains(&call.name),
            Some(target) if call.package.is_empty() => {
                let is_typed = |name| self.needs.typed & bit(name) != 0;
                let target = self.name(self.tree().bare(target));
                !dropped::is_exported(call.name) || target.is_some_and(is_typed)
            }
            Some(_) => !dropped::is_standard(call.package),
        };
        is_clear && !dropped::is_often_dropped(call.name)
    }
}
