//! Checks Swift files with the tree that the formatter reads.

mod calls;
mod conditions;
mod errors;
mod imports;
mod place;
mod processes;
mod references;
mod security;
mod tests;
mod unwraps;
mod workarounds;

use std::path::Path;

use xfmt_format::swift::{File, Id, Kind, NONE, Node, Tree};

use crate::{Finding, Message, Rule, text::Text};

use self::place::Place;

/// How far up the tree a check looks for what surrounds a node.
const FARTHEST: usize = 256;

#[derive(Default)]
pub(crate) struct Swift {
    file: File,
}

struct Check<'a> {
    source: &'a str,
    text: Text<'a>,
    tree: &'a Tree,
    place: Place,
    /// The last function that waited for a process, and whether it ignores how that ended.
    waits: Option<(Id, bool)>,
    findings: &'a mut Vec<Finding>,
}

impl Swift {
    pub(crate) fn check(
        &mut self,
        path: &Path,
        text: Text,
        read: Option<&File>,
        findings: &mut Vec<Finding>,
    ) {
        let Ok(source) = std::str::from_utf8(text.source) else {
            return;
        };
        if read.is_none() && self.file.read(source).is_err() {
            return;
        }
        let tree = &read.unwrap_or(&self.file).tree;
        let mut check = Check {
            source,
            text,
            tree,
            place: Place::of(path, source),
            waits: None,
            findings,
        };
        for id in 0..tree.count() as Id {
            check.node(id);
        }
    }
}

impl<'a> Check<'a> {
    fn node(&mut self, id: Id) {
        match self.tree.kind(id) {
            Node::File => self.check_imports(id),
            Node::Infix => self.check_infix(id),
            Node::IfExpr => self.check_if(id),
            Node::Ternary => self.check_ternary(id),
            Node::SwitchExpr => self.check_switch(id),
            Node::CodeBlockItem => {
                self.check_item(id);
                self.check_fixed_wait(id);
            }
            Node::IfConfigClause => self.check_disabled_section(id),
            Node::StringLiteral => self.check_text(id),
            Node::CodeBlockItemList => self.check_needless_bool(id),
            Node::CatchClause => self.check_catch(id),
            Node::ForceUnwrap => self.check_force_unwrap(id),
            Node::Try => self.check_try(id),
            Node::As => self.check_cast(id),
            Node::VariableDecl => self.check_variable(id),
            Node::FunctionDecl => self.check_test(id),
            Node::Attribute => self.check_attribute(id),
            Node::MacroExpansion => self.check_macro(id),
            Node::Call => self.check_call(id),
            Node::MemberAccess => self.check_member(id),
            _ => {}
        }
    }

    fn report(&mut self, rule: Rule, id: Id, message: impl Into<Message>) {
        self.report_at(rule, self.tree.first(id), message);
    }

    fn report_at(&mut self, rule: Rule, token: u32, message: impl Into<Message>) {
        let offset = self.start(token);
        self.findings.push(Finding::new(rule, offset, message));
    }

    /// Where a token starts, or the end of the file for `NONE`.
    fn start(&self, token: u32) -> usize {
        let token = self.tree.tokens.get(token as usize);
        token.map_or(self.source.len(), |token| token.start as usize)
    }

    fn end(&self, token: u32) -> usize {
        let token = self.tree.tokens.get(token as usize);
        token.map_or(self.source.len(), |token| token.end as usize)
    }

    fn word(&self, token: u32) -> &'a str {
        let token = self.tree.tokens.get(token as usize);
        token.map_or("", |token| token.text(self.source))
    }

    /// The indexes of the tokens below a node.
    fn tokens(&self, id: Id) -> std::ops::Range<u32> {
        match self.tree.first(id) {
            NONE => 0..0,
            first => first..self.tree.last(id) + 1,
        }
    }

    fn source_of(&self, id: Id) -> &'a str {
        let tokens = self.tokens(id);
        if tokens.is_empty() {
            return "";
        }
        let range = self.start(tokens.start)..self.end(tokens.end - 1);
        self.source.get(range).unwrap_or_default()
    }

    fn nodes(&self, id: Id) -> Vec<Id> {
        self.tree.nodes(id).collect()
    }

    fn is_same(&self, left: Id, right: Id) -> bool {
        let (left, right) = (self.tokens(left), self.tokens(right));
        left.len() == right.len() && left.zip(right).all(|(a, b)| self.word(a) == self.word(b))
    }

    /// Whether reading an expression twice may do something twice.
    fn has_effects(&self, id: Id) -> bool {
        self.tokens(id).any(|token| {
            matches!(
                self.tree.token_kind(token),
                Some(Kind::LeftParen | Kind::LeftBrace | Kind::Pound)
            ) || matches!(self.word(token), "await" | "try")
        })
    }

    fn has_comment(&self, id: Id) -> bool {
        let tokens = self.tokens(id);
        !tokens.is_empty()
            && self
                .text
                .has_comment(self.start(tokens.start)..self.end(tokens.end - 1))
    }

    /// The nodes around a node, innermost first.
    fn around(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        std::iter::successors(self.tree.parent(id), |&id| self.tree.parent(id)).take(FARTHEST)
    }

    /// The statements of a block or a closure.
    fn statements(&self, block: Id) -> Vec<Id> {
        let list = self.tree.child(block, Node::CodeBlockItemList);
        list.map(|list| self.nodes(list)).unwrap_or_default()
    }

    /// What a statement holds, without the nodes that only wrap it.
    fn inner(&self, item: Id) -> Option<Id> {
        let inner = self.tree.nodes(item).next()?;
        if self.tree.is(inner, Node::ExpressionStmt) {
            return self.tree.nodes(inner).next();
        }
        Some(inner)
    }

    /// The last name in `a.b.name(...)` or `name(...)`.
    fn callee(&self, call: Id) -> &'a str {
        let Some(callee) = self.tree.nodes(call).next() else {
            return "";
        };
        match self.tree.kind(callee) {
            Node::Reference => self.word(self.tree.first(callee)),
            Node::MemberAccess => self.member(callee),
            Node::GenericSpecialization => self.word(self.tree.first(callee)),
            _ => "",
        }
    }

    /// The name after the last dot.
    fn member(&self, access: Id) -> &'a str {
        let name = self.tree.nodes(access).next_back();
        name.map_or("", |name| self.word(self.tree.first(name)))
    }

    pub(super) fn last_closure(&self, call: Id) -> Option<Id> {
        self.tree.child(call, Node::Closure).or_else(|| {
            let argument = self.arguments(call).pop()?;
            self.tree.child(argument, Node::Closure)
        })
    }

    fn arguments(&self, call: Id) -> Vec<Id> {
        let list = self.tree.child(call, Node::ArgumentList);
        list.map(|list| self.nodes(list)).unwrap_or_default()
    }

    /// Whether every value in the brackets of a call is written out in the source.
    fn has_fixed_arguments(&self, call: Id) -> bool {
        let arguments = self.arguments(call);
        let is_fixed = |&argument: &Id| {
            self.tree
                .nodes(argument)
                .last()
                .is_some_and(|value| self.is_fixed(value))
        };
        !arguments.is_empty() && arguments.iter().all(is_fixed)
    }

    /// Whether a value is written out, as in `"a"`, `.a`, `\.a` or `[.a]`.
    fn is_fixed(&self, value: Id) -> bool {
        match self.tree.kind(value) {
            Node::Literal | Node::StringLiteral | Node::KeyPath => {
                !self.source_of(value).contains("\\(")
            }
            Node::MemberAccess => {
                self.tree.token_kind(self.tree.first(value)) == Some(Kind::Period)
            }
            Node::Array => {
                let list = self.tree.child(value, Node::ArrayList);
                let mut elements = list.into_iter().flat_map(|list| self.tree.nodes(list));
                elements.all(|element| {
                    let value = self.tree.nodes(element).next();
                    value.is_some_and(|value| {
                        !self.tree.is(value, Node::Array) && self.is_fixed(value)
                    })
                })
            }
            _ => false,
        }
    }
}
