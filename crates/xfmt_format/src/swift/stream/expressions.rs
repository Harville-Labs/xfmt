use super::{FOLLOWS_EFFECT, Stream};
use crate::swift::{
    item::{BLOCK, BreakKind, CONTINUATION, IGNORED, Item, MAY_CLOSE, OPEN, SPACE},
    token::Kind,
    tree::{Id, NONE, Node},
};

const CONTINUE: Item = BreakKind::Continue.spaced();
const SAME: Item = BreakKind::Same.spaced();

impl Stream<'_> {
    pub(super) fn visit_expression(&mut self, node: Id, kind: Node) {
        let (first, last) = (self.first(node), self.last(node));
        match kind {
            Node::MemberAccess | Node::PostfixIfConfig => self.chain(node),
            Node::Call | Node::SubscriptCall | Node::MacroExpansion => self.call(node),
            Node::TrailingClosure => self.trailing_closure_label(node),
            Node::Closure => self.closure(node),
            Node::ClosureSignature => self.closure_signature(node),
            Node::CaptureClause => self.bracket(first, last),
            Node::Capture => self.capture(node),
            Node::CaptureList => self.comma_region(node, false),
            Node::ArgumentList => self.comma_region(node, false),
            Node::ArrayList | Node::DictionaryList => self.collection(node),
            Node::Array => {
                let is_empty = self.list_is_empty(node);
                if !is_empty || self.gaps.has_comment(last) {
                    self.bracket(first, last);
                }
            }
            Node::Dictionary => {
                let is_empty = self.list_is_empty(node);
                if !is_empty || self.gaps.has_comment(first + 1) || self.gaps.has_comment(last) {
                    self.bracket(first, last);
                }
            }
            Node::Tuple => self.tuple(node),
            Node::Infix => self.infix(node),
            Node::Ternary => self.ternary(node),
            Node::As | Node::Is => {
                self.before(self.keyword(node), &[CONTINUE, OPEN]);
                if let Some(ty) = self.tree.nodes(node).next_back() {
                    self.before(self.first(ty), &[SPACE]);
                }
                self.after(last, &[Item::Close]);
            }
            Node::ArrowOperator => {
                let arrow = self.punctuation(node, Kind::Arrow);
                self.before(arrow, &[CONTINUE]);
                self.after(arrow, &[SPACE]);
            }
            Node::Try | Node::Await | Node::Unsafe => self.effect(node, kind),
            Node::Borrow | Node::Consume | Node::Copy | Node::PackElementExpr => {
                self.after(first, &[SPACE]);
            }
            Node::PackExpansionExpr => self.after(first, &[CONTINUE]),
            Node::NameArguments => {
                self.after(first, &[BLOCK.tight(), OPEN]);
                self.before(last, &[MAY_CLOSE.tight(), Item::Close]);
                let tree = self.tree;
                let count = tree.children(node).len();
                for name in tree.nodes(node).take(count.saturating_sub(3)) {
                    self.after(self.last(name), &[BreakKind::Same.tight()]);
                }
            }
            Node::KeyPath => {
                self.before(first, &[OPEN]);
                self.after(last, &[Item::Close]);
            }
            Node::KeyPathComponent => {
                let starts = self
                    .first(node)
                    .checked_sub(1)
                    .and_then(|previous| self.tree.token_kind(previous))
                    == Some(Kind::Backslash);
                if !starts {
                    let period = self.punctuation(node, Kind::Period);
                    self.before(period, &[BreakKind::Continue.tight()]);
                }
            }
            Node::KeyPathSubscript => {
                let tree = self.tree;
                let is_last = tree.parent(node).is_some_and(|component| {
                    tree.parent(component)
                        .and_then(|path| tree.nodes(path).next_back())
                        == Some(component)
                });
                if let Some(list) = self.child(node, Node::ArgumentList) {
                    self.arguments(list, first, last, !is_last);
                }
            }
            Node::GuardWhere => {
                let gap = if self.tree.parent_is(node, Node::CatchItem) {
                    CONTINUE
                } else {
                    SAME
                };
                self.before(first, &[gap, OPEN]);
                self.after(first, &[CONTINUE]);
                self.after(last, &[Item::Close]);
            }
            Node::MatchingCondition => {
                self.before(first, &[OPEN]);
                self.after(first, &[CONTINUE]);
                self.after(last, &[Item::Close]);
            }
            Node::BindingCondition => {
                self.after(first, &[CONTINUE]);
                if let Some(annotation) = self.child(node, Node::TypeAnnotation) {
                    self.type_annotation(annotation);
                }
                self.initial_value(node);
            }
            Node::InitializerClause => {
                self.before(first, &[SPACE]);
                let is_done = self.tree.parent(node).is_some_and(|parent| {
                    matches!(
                        self.tree.kind(parent),
                        Node::PatternBinding | Node::BindingCondition | Node::EnumCaseElement
                    )
                });
                if !is_done {
                    self.after(first, &[CONTINUE]);
                }
            }
            Node::ValueBindingPattern => self.after(first, &[CONTINUE]),
            Node::IsPattern => self.after(first, &[SPACE]),
            Node::TuplePattern => self.bracket(first, last),
            Node::TuplePatternList => self.comma_region(node, false),
            Node::TuplePatternElement | Node::ShorthandParameter => {
                self.after(self.punctuation(node, Kind::Comma), &[SAME]);
            }
            _ => self.visit_type(node, kind),
        }
    }

    fn collection(&mut self, list: Id) {
        self.break_between(list, SAME);
        let tree = self.tree;
        for element in tree.nodes(list) {
            self.tuple_element(element);
        }
        self.comma_region(list, true);
    }

    fn tuple_element(&mut self, element: Id) {
        self.before(self.first(element), &[OPEN]);
        self.after(self.punctuation(element, Kind::Colon), &[CONTINUE]);
        self.after(self.last(element), &[Item::Close]);
        self.closes(self.punctuation(element, Kind::Comma), element);
    }

    fn tuple(&mut self, node: Id) {
        let Some(list) = self.child(node, Node::ArgumentList) else {
            return;
        };
        let open = self.punctuation(node, Kind::LeftParen);
        let close = self.punctuation(node, Kind::RightParen);
        let tree = self.tree;
        match tree.children(list).len() {
            0 => {}
            1 => {
                self.after(open, &[OPEN]);
                self.before(close, &[Item::Close]);
                self.closes(close, node);
                if self.gaps.has_line_comment(open + 1) {
                    self.after(open, &[BreakKind::Continue.tight()]);
                }
            }
            _ => {
                self.bracket(open, close);
                self.break_between(list, SAME);
                for element in tree.nodes(list) {
                    self.tuple_element(element);
                }
            }
        }
    }

    fn ternary(&mut self, node: Id) {
        let question = self.tree.direct_tokens(node).next().unwrap_or(NONE);
        let colon = self.punctuation(node, Kind::Colon);
        self.before(question, &[CONTINUATION.spaced(), OPEN]);
        self.after(question, &[SPACE]);
        self.before(colon, &[MAY_CLOSE.tight(), CONTINUATION.spaced(), OPEN]);
        self.after(colon, &[SPACE]);
        if let Some(other) = self.tree.nodes(node).next_back() {
            let end = self
                .outer_brackets(other)
                .unwrap_or_else(|| self.last(other));
            self.after(end, &[MAY_CLOSE.tight(), Item::Close, Item::Close]);
        }
    }

    fn effect(&mut self, node: Id, kind: Node) {
        let Some(value) = self.tree.nodes(node).next_back() else {
            return;
        };
        let first = self.first(value);
        self.flag(first, FOLLOWS_EFFECT);
        let gap = if kind == Node::Unsafe {
            SPACE
        } else {
            BreakKind::Continue.with(1, IGNORED)
        };
        self.before(first, &[gap]);
        let is_inside = self
            .tree
            .parent(node)
            .is_some_and(|parent| self.is_effect(parent));
        if is_inside {
            return;
        }
        if let Some(anchor) = self.anchor(value) {
            self.before(self.first(node), &[OPEN]);
            self.after(anchor, &[Item::Close]);
        }
    }

    /// The token that stays on the line of `try` or `await`.
    fn anchor(&self, expression: Id) -> Option<u32> {
        let tree = self.tree;
        let mut at = expression;
        loop {
            match tree.kind(at) {
                Node::Try | Node::Await | Node::Unsafe => at = tree.nodes(at).next_back()?,
                Node::Call | Node::SubscriptCall => at = tree.children(at).first()?.as_node()?,
                Node::MemberAccess => {
                    let base = tree.children(at).first()?.as_node()?;
                    if tree.is(base, Node::Reference) {
                        let name = tree.nodes(at).next_back()?;
                        return Some(self.base_name(name));
                    }
                    at = base;
                }
                Node::Reference => return Some(self.last(at)),
                _ => return None,
            }
        }
    }
}
