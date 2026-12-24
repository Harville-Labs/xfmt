use super::{CONTINUES, Stream};
use crate::swift::{
    item::{BLOCK, BreakKind, CONTINUATION, Item, MAY_CLOSE, OPEN, SPACE},
    token::Kind,
    tree::{Child, Id, NONE, Node},
};

/// How the right side of an operator is indented.
#[derive(Clone, Copy)]
pub(super) struct Stacked {
    /// The last token that is indented.
    pub last: u32,
    pub resets: bool,
    pub kind: BreakKind,
    pub is_grouped: bool,
}

fn node(child: Child) -> Id {
    child.as_node().unwrap_or(NONE)
}

impl Stream<'_> {
    pub(super) fn is_effect(&self, node: Id) -> bool {
        matches!(self.tree.kind(node), Node::Try | Node::Await | Node::Unsafe)
    }

    fn operand(&self, id: Id, index: usize) -> Option<Id> {
        self.tree.children(id).get(index)?.as_node()
    }

    pub(super) fn is_compound(&self, expression: Id) -> bool {
        let mut at = expression;
        loop {
            match self.tree.kind(at) {
                Node::Infix | Node::Ternary | Node::Is | Node::As => return true,
                _ if self.is_effect(at) => match self.tree.nodes(at).next() {
                    Some(inner) => at = inner,
                    None => return false,
                },
                Node::Tuple => match self.sole_argument(at) {
                    Some(inner) => at = inner,
                    None => return false,
                },
                _ => return false,
            }
        }
    }

    /// The value in parentheses, if there is exactly one.
    fn sole_argument(&self, tuple: Id) -> Option<Id> {
        let list = self.child(tuple, Node::ArgumentList)?;
        match self.tree.children(list) {
            [argument] => self.tree.nodes(node(*argument)).next(),
            _ => None,
        }
    }

    fn is_assignment(&self, operator: Id) -> bool {
        self.tree.is(operator, Node::Assignment)
            || (self.tree.is(operator, Node::BinaryOperator)
                && matches!(
                    self.text(self.first(operator)),
                    "*=" | "&*="
                        | "/="
                        | "%="
                        | "+="
                        | "&+="
                        | "-="
                        | "&-="
                        | "<<="
                        | "&<<="
                        | ">>="
                        | "&>>="
                        | "&="
                        | "^="
                        | "|="
                ))
    }

    fn leftmost(&self, expression: Id, is_match: impl Fn(Id) -> bool) -> Option<Id> {
        let mut at = expression;
        loop {
            if is_match(at) {
                return Some(at);
            }
            let index = match self.tree.kind(at) {
                Node::Infix
                | Node::As
                | Node::Is
                | Node::ForceUnwrap
                | Node::OptionalChaining
                | Node::PostfixOperator
                | Node::Ternary
                | Node::Call
                | Node::SubscriptCall
                | Node::MemberAccess
                | Node::PostfixIfConfig => 0,
                Node::PrefixOperator => 1,
                _ => return None,
            };
            at = self.operand(at, index)?;
        }
    }

    pub(super) fn leading_multiline_string(&self, expression: Id) -> Option<Id> {
        self.leftmost(expression, |id| {
            self.tree.is(id, Node::StringLiteral) && self.tree.has_token(id, Kind::MultilineString)
        })
    }

    fn leading_parentheses(&self, expression: Id) -> Option<Id> {
        let mut at = expression;
        loop {
            match self.tree.kind(at) {
                Node::Tuple => return self.sole_argument(at).map(|_| at),
                Node::Infix | Node::Ternary => at = self.operand(at, 0)?,
                _ => return None,
            }
        }
    }

    /// The last token of the brackets that end right after a node, as far as they go.
    pub(super) fn outer_brackets(&self, inner: Id) -> Option<u32> {
        let mut found = None;
        let mut last = self.last(inner);
        loop {
            let owner = self.notes.closes.get(last as usize + 1).copied();
            match owner {
                Some(owner) if owner != NONE => {
                    last = self.last(owner);
                    found = Some(last);
                }
                _ => return found,
            }
        }
    }

    pub(super) fn stacked(&mut self, operator: Option<Id>, right: Id) -> Option<Stacked> {
        let continuation = |last, resets, is_grouped| {
            Some(Stacked {
                last,
                resets,
                kind: CONTINUATION,
                is_grouped,
            })
        };
        let is_logical =
            operator.is_some_and(|operator| matches!(self.text(self.first(operator)), "&&" | "||"));
        if is_logical {
            let last = self
                .outer_brackets(right)
                .unwrap_or_else(|| self.last(right));
            return continuation(last, true, true);
        }
        if self.tree.is(right, Node::Ternary) {
            let condition = self.operand(right, 0)?;
            return continuation(self.last(condition), false, true);
        }
        if let Some(parentheses) = self.leading_parentheses(right) {
            if let Some(last) = self.outer_brackets(right) {
                return continuation(last, true, false);
            }
            let inner = self.sole_argument(parentheses)?;
            let string = self.punctuation(inner, Kind::MultilineString);
            if string != NONE && self.tree.is(inner, Node::StringLiteral) {
                self.flag(string, CONTINUES);
                return None;
            }
            return continuation(self.last(parentheses), false, false);
        }
        if let Some(string) = self.leading_multiline_string(right) {
            return Some(Stacked {
                last: self.last(string),
                resets: false,
                kind: BLOCK,
                is_grouped: false,
            });
        }
        let branching = self.leftmost(right, |id| {
            matches!(self.tree.kind(id), Node::IfExpr | Node::SwitchExpr)
        })?;
        Some(Stacked {
            last: self.last(branching),
            resets: false,
            kind: BLOCK,
            is_grouped: true,
        })
    }

    /// Lays out the value after `=`, and returns whether it did more than indent it.
    pub(super) fn value_after(&mut self, equal: u32, value: Id) {
        let Some(stacked) = self.stacked(None, value) else {
            self.after(equal, &[BreakKind::Continue.spaced()]);
            return;
        };
        self.after(equal, stacked.opening());
        self.after(stacked.last, stacked.closing());
    }

    fn needs_spaces(&self, operator: Id) -> bool {
        let token = self.first(operator);
        if !self.tree.is(operator, Node::BinaryOperator)
            || !matches!(self.text(token), "..." | "..<")
        {
            return true;
        }
        token
            .checked_sub(1)
            .and_then(|previous| self.tree.token_kind(previous))
            == Some(Kind::PostfixOperator)
            || matches!(
                self.tree.token_kind(token + 1),
                Some(Kind::PrefixOperator | Kind::Period)
            )
    }

    pub(super) fn infix(&mut self, id: Id) {
        let [_, operator, right] = *self.tree.children(id) else {
            return;
        };
        let (operator, right) = (node(operator), node(right));
        if self.tree.is(operator, Node::ArrowOperator) {
            return;
        }
        let assigns = self.is_assignment(operator);
        let right_kind = self.tree.kind(right);
        if matches!(right_kind, Node::MemberAccess | Node::SubscriptCall)
            || (right_kind == Node::Call && !assigns)
        {
            self.before(self.first(right), &[OPEN]);
            self.after(self.last(right), &[Item::Close]);
        }
        if !self.needs_spaces(operator) {
            return;
        }
        let stacked = self.stacked(Some(operator), right);
        let (first, last) = (self.first(operator), self.last(operator));
        if assigns {
            let mut items = [BreakKind::Continue.spaced(), OPEN, OPEN];
            let mut count = 1;
            if let Some(stacked) = stacked {
                items[0] = stacked.kind.spaced();
                count += usize::from(stacked.is_grouped);
                self.after(stacked.last, stacked.closing());
            }
            if self.is_compound(right) && self.leading_multiline_string(right).is_none() {
                count += 1;
                self.after(self.last(right), &[Item::Close]);
            }
            self.after(last, &items[..count]);
            self.before(first, &[SPACE]);
            return;
        }
        if let Some(stacked) = stacked {
            self.before(first, stacked.opening());
            if stacked.resets {
                let closing = [BreakKind::Reset.tight(), MAY_CLOSE.tight(), Item::Close];
                self.after(
                    stacked.last,
                    &closing[..2 + usize::from(stacked.is_grouped)],
                );
            } else {
                self.after(stacked.last, stacked.closing());
            }
        } else {
            self.before(first, &[BreakKind::Continue.spaced()]);
        }
        self.after(last, &[SPACE]);
    }
}

impl Stacked {
    pub fn opening(self) -> &'static [Item] {
        const ITEMS: [[Item; 2]; 2] = [[BLOCK.spaced(), OPEN], [CONTINUATION.spaced(), OPEN]];
        let items = &ITEMS[usize::from(self.kind == CONTINUATION)];
        &items[..1 + usize::from(self.is_grouped)]
    }

    pub fn closing(self) -> &'static [Item] {
        const ITEMS: [Item; 2] = [MAY_CLOSE.tight(), Item::Close];
        &ITEMS[..1 + usize::from(self.is_grouped)]
    }
}
