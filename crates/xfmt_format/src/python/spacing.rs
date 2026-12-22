use super::{
    head::Head,
    lex::Unit,
    token::{Kind, Token},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Statement,
    Group,
    Parameters,
    TypeParameters,
    Index,
}

#[derive(Debug, Clone, Copy)]
struct Scope {
    place: Place,
    open: usize,
    lambdas: u8,
    annotated: bool,
    sliced: bool,
}

/// What a unit needs beyond printing its tokens on one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Plain,
    NeedsLayout,
}

/// Sets `space` on every token that has a space before it when printed on one line. Returns
/// the offset of a token that cannot follow the one before it.
pub(crate) fn annotate(unit: &mut Unit) -> Result<Shape, usize> {
    let mut shape = Shape::Plain;
    let mut scopes = Scopes {
        current: Scope::at(Place::Statement, 0),
        outer: Vec::new(),
    };
    let head = unit.head;
    let has_parameters = matches!(head, Head::Def | Head::Class | Head::TypeAlias);
    let mut previous = Kind::End;
    let mut previous_unary = false;
    let mut assign_spaced = false;
    unit.powers.clear();
    for at in 0..unit.tokens.len() {
        let kind = unit.tokens[at].kind;
        let after_operand = previous.ends_operand();
        let mut unary = false;
        let space = match kind {
            Kind::Comma | Kind::CloseParen | Kind::CloseBracket | Kind::CloseBrace => {
                let has_no_bases = head == Head::Class && previous == Kind::OpenParen;
                if kind != Kind::Comma && (previous == Kind::Comma || has_no_bases) {
                    shape = Shape::NeedsLayout;
                }
                if kind == Kind::Comma {
                    scopes.current.annotated = false;
                } else {
                    let closed = scopes.close();
                    if closed.sliced {
                        space_slices(&mut unit.tokens, closed.open, at);
                    }
                }
                false
            }
            Kind::Colon => {
                if previous == Kind::Comma && scopes.is_statement() {
                    shape = Shape::NeedsLayout;
                }
                let scope = &mut scopes.current;
                if scope.lambdas > 0 {
                    scope.lambdas -= 1;
                    if unit
                        .tokens
                        .get(at + 1)
                        .is_some_and(|next| next.kind == Kind::OpenParen)
                    {
                        shape = Shape::NeedsLayout;
                    }
                } else {
                    scope.annotated = true;
                    scope.sliced |= scope.place == Place::Index;
                }
                false
            }
            Kind::Dot => {
                if previous == Kind::Number {
                    shape = Shape::NeedsLayout;
                }
                head == Head::From && at == 1
            }
            Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace => {
                let place = match kind {
                    Kind::OpenBracket if has_parameters && scopes.is_statement() => {
                        Place::TypeParameters
                    }
                    Kind::OpenBracket if after_operand => Place::Index,
                    Kind::OpenParen if head == Head::Def && scopes.is_statement() => {
                        Place::Parameters
                    }
                    _ => Place::Group,
                };
                if !after_operand && kind == Kind::OpenParen {
                    let doubled = previous == Kind::OpenParen;
                    if scopes.is_statement() || doubled || previous == Kind::Await {
                        shape = Shape::NeedsLayout;
                    }
                }
                if after_operand && kind == Kind::OpenBrace {
                    return Err(unit.tokens[at].start as usize);
                }
                scopes.open(Scope::at(place, at));
                !after_operand && spaced_after(previous, previous_unary)
            }
            Kind::Star if at == 1 && head == Head::Except => false,
            Kind::Star | Kind::DoubleStar | Kind::Minus | Kind::Plus | Kind::Tilde
                if !after_operand =>
            {
                unary = true;
                spaced_after(previous, previous_unary)
            }
            Kind::DoubleStar => {
                unit.powers.push(at as u32);
                true
            }
            Kind::At if at == 0 => {
                unary = true;
                false
            }
            Kind::Assign => {
                if previous == Kind::Comma {
                    shape = Shape::NeedsLayout;
                }
                assign_spaced = scopes.spaces_assign();
                assign_spaced
            }
            Kind::Star
            | Kind::Minus
            | Kind::Plus
            | Kind::Slash
            | Kind::DoubleSlash
            | Kind::Percent
            | Kind::Shift
            | Kind::Ampersand
            | Kind::Caret
            | Kind::Pipe
            | Kind::Compare
            | Kind::At
            | Kind::AugmentedAssign
            | Kind::Arrow
            | Kind::Walrus => true,
            Kind::Name if previous == Kind::Ellipsis && head == Head::From => false,
            Kind::Name | Kind::Number | Kind::String | Kind::Ellipsis => {
                if after_operand {
                    if previous != Kind::String || kind != Kind::String {
                        return Err(unit.tokens[at].start as usize);
                    }
                    shape = Shape::NeedsLayout;
                }
                after_operand || spaced_after(previous, previous_unary)
            }
            _ => {
                if kind == Kind::Lambda {
                    scopes.current.lambdas += 1;
                }
                if previous == Kind::Comma && kind == Kind::In {
                    shape = Shape::NeedsLayout;
                }
                spaced_word(previous, previous_unary, head)
            }
        };
        let space = if previous == Kind::Assign {
            assign_spaced
        } else {
            space
        };
        unit.tokens[at].space = space && at > 0;
        let soft_keyword = at == 0 && matches!(head, Head::Match | Head::Case | Head::TypeAlias);
        previous = if soft_keyword { Kind::Keyword } else { kind };
        previous_unary = unary;
    }
    if hug_powers(unit) || previous == Kind::Comma {
        shape = Shape::NeedsLayout;
    }
    Ok(shape)
}

struct Scopes {
    current: Scope,
    outer: Vec<Scope>,
}

impl Scopes {
    fn is_statement(&self) -> bool {
        self.current.place == Place::Statement
    }

    fn open(&mut self, scope: Scope) {
        self.outer.push(std::mem::replace(&mut self.current, scope));
    }

    fn close(&mut self) -> Scope {
        let outer = self
            .outer
            .pop()
            .unwrap_or_else(|| Scope::at(Place::Statement, 0));
        std::mem::replace(&mut self.current, outer)
    }

    fn spaces_assign(&self) -> bool {
        let scope = self.current;
        scope.lambdas == 0
            && match scope.place {
                Place::Statement | Place::TypeParameters => true,
                Place::Parameters => scope.annotated,
                Place::Group | Place::Index => false,
            }
    }
}

impl Scope {
    fn at(place: Place, open: usize) -> Self {
        Self {
            place,
            open,
            lambdas: 0,
            annotated: false,
            sliced: false,
        }
    }
}

fn spaced_after(previous: Kind, previous_unary: bool) -> bool {
    !previous_unary
        && !matches!(
            previous,
            Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace | Kind::Dot | Kind::End
        )
}

fn spaced_word(previous: Kind, previous_unary: bool, head: Head) -> bool {
    if previous == Kind::Dot {
        return head == Head::From;
    }
    spaced_after(previous, previous_unary)
}

fn space_slices(tokens: &mut [Token], open: usize, close: usize) {
    let mut item = open + 1;
    let mut part = open + 1;
    let mut simple = true;
    let mut colons = false;
    let mut lambdas = 0;
    let mut at = open + 1;
    while at <= close {
        let kind = tokens[at].kind;
        if kind.opens() {
            at = tokens[at].pair as usize + 1;
            continue;
        }
        lambdas += usize::from(kind == Kind::Lambda);
        if lambdas > 0 && kind == Kind::Colon {
            lambdas -= 1;
            at += 1;
            continue;
        }
        let ends_item = at == close || kind == Kind::Comma;
        if ends_item || kind == Kind::Colon {
            simple &= is_simple_bound(&tokens[part..at]);
            colons |= kind == Kind::Colon;
            part = at + 1;
        }
        if ends_item {
            if colons {
                space_slice(tokens, item, at, simple);
            }
            item = at + 1;
            simple = true;
            colons = false;
        }
        at += 1;
    }
}

fn is_simple_bound(tokens: &[Token]) -> bool {
    let operand = tokens
        .iter()
        .position(|token| {
            !matches!(
                token.kind,
                Kind::Minus | Kind::Plus | Kind::Tilde | Kind::Not
            )
        })
        .unwrap_or(tokens.len());
    match &tokens[operand..] {
        [] => true,
        [only] => only.kind.ends_operand(),
        _ => false,
    }
}

fn space_slice(tokens: &mut [Token], start: usize, end: usize, simple: bool) {
    let mut at = start;
    while at < end {
        if tokens[at].kind.opens() {
            at = tokens[at].pair as usize + 1;
            continue;
        }
        if tokens[at].kind == Kind::Colon {
            let after_colon = at > start && tokens[at - 1].kind == Kind::Colon;
            tokens[at].space = if at > start {
                !simple && !after_colon
            } else {
                tokens[at - 1].kind == Kind::Comma
            };
            if at + 1 < end {
                tokens[at + 1].space = !simple && tokens[at + 1].kind != Kind::Colon;
            }
        }
        at += 1;
    }
}

/// Removes the spaces around `**` between simple operands. Returns true when a unary operator
/// before a power needs parentheses.
fn hug_powers(unit: &mut Unit) -> bool {
    let mut needs_parentheses = false;
    for &at in &unit.powers {
        let at = at as usize;
        let left = simple_operand_start(&unit.tokens, at - 1);
        let right = is_simple_right(&unit.tokens, at + 1);
        let start = left.unwrap_or_else(|| operand_start(&unit.tokens, at - 1));
        needs_parentheses |= start > 0
            && matches!(
                unit.tokens[start - 1].kind,
                Kind::Minus | Kind::Plus | Kind::Tilde
            )
            && !unit
                .tokens
                .get(start.wrapping_sub(2))
                .is_some_and(|token| token.kind.ends_operand());
        if left.is_some() && right {
            unit.tokens[at].space = false;
            if let Some(next) = unit.tokens.get_mut(at + 1) {
                next.space = false;
            }
        }
    }
    needs_parentheses
}

fn simple_operand_start(tokens: &[Token], end: usize) -> Option<usize> {
    match tokens[end].kind {
        Kind::Number => Some(end),
        Kind::Name => {
            let mut at = end;
            while at >= 1 && tokens[at - 1].kind == Kind::Dot {
                if at < 2 || tokens[at - 2].kind != Kind::Name {
                    return None;
                }
                at -= 2;
            }
            Some(at)
        }
        _ => None,
    }
}

fn operand_start(tokens: &[Token], end: usize) -> usize {
    let mut at = end;
    loop {
        if tokens[at].kind.closes() {
            at = tokens[at].pair as usize;
        }
        let Some(before) = at.checked_sub(1) else {
            return at;
        };
        let continues = match tokens[before].kind {
            Kind::Dot => true,
            _ => tokens[at].kind.opens() && tokens[before].kind.ends_operand(),
        };
        if !continues {
            return at;
        }
        at = before;
        if tokens[before].kind == Kind::Dot {
            match before.checked_sub(1) {
                Some(value) => at = value,
                None => return at,
            }
        }
    }
}

fn is_simple_right(tokens: &[Token], start: usize) -> bool {
    let kind = |at: usize| tokens.get(at).map_or(Kind::End, |token| token.kind);
    let mut at = start;
    while matches!(kind(at), Kind::Minus | Kind::Plus | Kind::Tilde) {
        at += 1;
    }
    match kind(at) {
        Kind::Number => kind(at + 1) != Kind::Dot,
        Kind::Name => {
            while kind(at + 1) == Kind::Dot && kind(at + 2) == Kind::Name {
                at += 2;
            }
            !matches!(
                kind(at + 1),
                Kind::Dot | Kind::OpenParen | Kind::OpenBracket
            )
        }
        _ => false,
    }
}
