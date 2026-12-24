use super::{FOLLOWS_EFFECT, Stream};
use crate::swift::{
    item::{BLOCK, BreakKind, ELECTIVE, IGNORED, Item, MAY_CLOSE, OPEN, SOFT, SPACE},
    token::Kind,
    tree::{Id, NONE, Node},
};

impl Stream<'_> {
    /// The closure after the brackets of a call.
    fn trailing_closure(&self, call: Id) -> Option<Id> {
        let children = self.tree.children(call);
        let closure = children.get(children.len().checked_sub(2)?)?.as_node()?;
        self.tree.is(closure, Node::Closure).then_some(closure)
    }

    fn is_compact(&self, arguments: Id) -> bool {
        let [argument] = self.tree.children(arguments) else {
            return false;
        };
        argument
            .as_node()
            .and_then(|argument| self.tree.nodes(argument).next())
            .is_some_and(|value| {
                matches!(
                    self.tree.kind(value),
                    Node::Array | Node::Dictionary | Node::Closure
                ) || (self.hugs && self.is_plain_call(value))
            })
    }

    /// Whether a call that takes more than one line names what it calls without other calls.
    fn is_plain_call(&self, value: Id) -> bool {
        let tree = self.tree;
        match tree.kind(value) {
            Node::MacroExpansion => {}
            Node::Call => {
                let Some(mut called) = tree.nodes(value).next() else {
                    return false;
                };
                while tree.is(called, Node::MemberAccess) {
                    match tree
                        .children(called)
                        .first()
                        .and_then(|child| child.as_node())
                    {
                        Some(base) => called = base,
                        None => break,
                    }
                }
                if !matches!(tree.kind(called), Node::Reference | Node::MemberAccess) {
                    return false;
                }
            }
            _ => return false,
        }
        self.child(value, Node::ArgumentList).is_some_and(|list| {
            !tree.is_empty(list)
                && (self.first(list)..=self.last(value))
                    .any(|token| tree.tokens[token as usize].starts_line)
        })
    }

    /// Whether the only argument of a call is a call that takes more than one line.
    fn hugs_call(&self, arguments: Id) -> bool {
        self.hugs
            && self.is_compact(arguments)
            && self.tree.nodes(arguments).all(|argument| {
                self.tree
                    .nodes(argument)
                    .next()
                    .is_some_and(|value| self.is_plain_call(value))
            })
    }

    pub(super) fn call(&mut self, call: Id) {
        let tree = self.tree;
        let kind = tree.kind(call);
        let Some(arguments) = self.child(call, Node::ArgumentList) else {
            return;
        };
        let (open, close) = if kind == Node::SubscriptCall {
            (Kind::LeftSquare, Kind::RightSquare)
        } else {
            (Kind::LeftParen, Kind::RightParen)
        };
        if matches!(kind, Node::Call | Node::SubscriptCall) {
            self.chain(call);
            self.group_called(call, kind == Node::Call);
        }
        let closure = self.trailing_closure(call);
        let is_compact = self.is_compact(arguments);
        let is_in_chain = tree.parent(call).is_some_and(|parent| {
            matches!(
                tree.kind(parent),
                Node::MemberAccess | Node::PostfixIfConfig
            )
        });
        let must_break = kind != Node::MacroExpansionDecl
            && ((closure.is_some() && (!is_compact || kind == Node::SubscriptCall))
                || (is_in_chain && !is_compact));
        if let Some(closure) = closure {
            self.before(self.first(closure), &[BreakKind::Same.with(1, IGNORED)]);
        }
        self.arguments(
            arguments,
            self.punctuation(call, open),
            self.punctuation(call, close),
            must_break,
        );
    }

    /// Keeps `name.method` together at the start of a chain.
    fn group_called(&mut self, call: Id, checks_effect: bool) {
        let tree = self.tree;
        let Some(member) = tree
            .children(call)
            .first()
            .and_then(|child| child.as_node())
        else {
            return;
        };
        if !tree.is(member, Node::MemberAccess) {
            return;
        }
        let mut nodes = tree.nodes(member);
        let (Some(base), Some(name)) = (nodes.next(), nodes.next()) else {
            return;
        };
        let first = self.first(base);
        if tree.is(base, Node::Reference)
            && !(checks_effect && self.has_flag(first, FOLLOWS_EFFECT))
        {
            self.before(first, &[OPEN]);
            self.after(self.base_name(name), &[Item::Close]);
        }
    }

    pub(super) fn base_name(&self, reference: Id) -> u32 {
        self.tree
            .direct_tokens(reference)
            .last()
            .unwrap_or_else(|| self.last(reference))
    }

    pub(super) fn arguments(&mut self, list: Id, open: u32, close: u32, must_break: bool) {
        let tree = self.tree;
        let count = tree.children(list).len();
        let is_grouped = !self.is_compact(list);
        if count > 0 {
            let items = 1 + usize::from(is_grouped);
            let closing = BreakKind::Close { must_break };
            let (opening, closing) = if self.hugs_call(list) {
                (BLOCK.with(0, IGNORED), closing.with(0, IGNORED))
            } else {
                (BLOCK.tight(), closing.tight())
            };
            self.after(open, &[opening, OPEN][..items]);
            self.before(close, &[closing, Item::Close][..items]);
        }
        for argument in tree.nodes(list) {
            self.closes(self.punctuation(argument, Kind::Comma), argument);
            self.argument(argument, is_grouped);
        }
    }

    fn argument(&mut self, argument: Id, is_grouped: bool) {
        if is_grouped {
            self.before(self.first(argument), &[OPEN]);
        }
        let colon = self.punctuation(argument, Kind::Colon);
        let comma = self.punctuation(argument, Kind::Comma);
        let Some(value) = self.tree.nodes(argument).next() else {
            return;
        };
        const END: &[Item] = &[MAY_CLOSE.tight()];
        let mut end: &[Item] = &[];
        if colon != NONE {
            let starts_bracket = matches!(
                self.tree.token_kind(self.first(value)),
                Some(Kind::LeftBrace | Kind::LeftParen | Kind::LeftSquare)
            );
            let gap = if starts_bracket {
                SPACE
            } else {
                BreakKind::Continue.spaced()
            };
            if self.leading_multiline_string(value).is_some() {
                self.after(colon, &[gap, BLOCK.tight()]);
                end = END;
            } else {
                self.after(colon, &[gap]);
            }
        }
        let next = BreakKind::Same.spaced();
        if comma != NONE {
            self.before(comma, end);
            let items = [Item::Close, next];
            self.after(comma, &items[usize::from(!is_grouped)..]);
        } else if is_grouped {
            let items = [MAY_CLOSE.tight(), Item::Close];
            self.after(self.last(argument), &items[1 - end.len()..]);
        }
    }

    pub(super) fn trailing_closure_label(&mut self, node: Id) {
        self.before(self.keyword(node), &[SPACE]);
        self.after(self.punctuation(node, Kind::Colon), &[SPACE]);
    }

    fn must_break_closure(&self, closure: Id) -> bool {
        let Some(parent) = self.tree.parent(closure) else {
            return false;
        };
        match self.tree.kind(parent) {
            Node::TrailingClosure => self
                .tree
                .parent(parent)
                .is_some_and(|list| self.tree.parent_is(list, Node::Call)),
            Node::Call => {
                self.trailing_closure(parent) == Some(closure)
                    && self
                        .child(parent, Node::TrailingClosureList)
                        .is_some_and(|list| !self.tree.is_empty(list))
            }
            _ => false,
        }
    }

    pub(super) fn closure(&mut self, closure: Id) {
        let Some(statements) = self.child(closure, Node::CodeBlockItemList) else {
            return;
        };
        let count = self.tree.children(statements).len();
        let newlines = if count > 1 || self.must_break_closure(closure) {
            SOFT
        } else {
            ELECTIVE
        };
        let Some(signature) = self.child(closure, Node::ClosureSignature) else {
            self.braces_with(closure, Node::CodeBlockItemList, false, newlines);
            return;
        };
        self.after(
            self.punctuation(closure, Kind::LeftBrace),
            &[BLOCK.spaced()],
        );
        self.after(
            self.last(signature),
            &[BreakKind::Same.with(u8::from(count > 0), newlines)],
        );
        self.before(
            self.punctuation(closure, Kind::RightBrace),
            &[crate::swift::item::CLOSE.spaced()],
        );
    }

    pub(super) fn closure_signature(&mut self, signature: Id) {
        let same = BreakKind::Same.spaced();
        self.before(self.first(signature), &[OPEN]);
        let capture = self.child(signature, Node::CaptureClause);
        let clause = self.child(signature, Node::ClosureParameterClause);
        let shorthand = self.child(signature, Node::ShorthandParameterList);
        let parameters = clause.or(shorthand);
        self.attribute_list(
            self.child(signature, Node::AttributeList),
            parameters.is_none() && capture.is_none(),
            same,
            true,
        );
        if let Some(parameters) = parameters {
            if let Some(capture) = capture {
                self.after(self.last(capture), &[same]);
            }
            self.before(self.first(parameters), &[OPEN]);
            self.after(self.last(parameters), &[Item::Close]);
            self.parameters(clause, true);
        }
        if let Some(clause) = self.child(signature, Node::ReturnClause) {
            self.before(self.first(clause), &[BreakKind::Continue.spaced()]);
        }
        let end = self.last(signature);
        self.after(end, &[Item::Close]);
        self.before(end, &[same]);
    }

    pub(super) fn capture(&mut self, capture: Id) {
        self.before(self.first(capture), &[OPEN]);
        if let Some(specifier) = self.child(capture, Node::CaptureSpecifier) {
            self.after(self.last(specifier), &[BreakKind::Continue.spaced()]);
        }
        let comma = self.punctuation(capture, Kind::Comma);
        if comma == NONE {
            self.after(self.last(capture), &[Item::Close]);
        } else {
            self.before(comma, &[Item::Close]);
            self.after(comma, &[BreakKind::Same.spaced()]);
        }
    }
}
