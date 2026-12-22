use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node, flag},
        token::Kind as Token,
    },
    Writer,
};

impl Writer<'_> {
    pub(super) fn array(&mut self, node: &Node) {
        if node.a == NONE {
            return self.empty("[", "]", node.end);
        }
        let is_broken = self.holds_only_rich_items(node.a) && !self.is_array_pattern();
        let is_numeric = self.is_numeric(node);
        let group = if is_broken {
            Group::Broken
        } else {
            Group::Fits
        };
        let hugged = self.style.hug && !is_numeric && self.hugs_item(node);
        if hugged {
            self.word("[");
            self.node(node.a);
            self.trailing_last(self.get(node.a).end, node.end - 1);
            self.word("]");
            return;
        }
        if self.style.hug && self.wraps_call(node.a) && !self.has_comment_between(node) {
            return self.wrapper("[", node.a, "]");
        }
        self.group(group, |w| {
            w.word("[");
            w.bracketed(When::BROKEN, |w| {
                if is_numeric {
                    w.numbers(node);
                } else {
                    w.items(node);
                }
                w.closing(node.end - 1);
            });
            w.word("]");
        });
    }

    fn items(&mut self, node: &Node) {
        self.list(node.a, |w, item, child| {
            w.group(Group::Fits, |w| w.node(item));
            if child.next == NONE {
                w.trailing_last(child.end, node.end - 1);
                match child.kind {
                    Kind::Hole => w.word(","),
                    Kind::Spread if w.is_array_pattern() => {}
                    _ => w.doc.word_when(",", When::BROKEN),
                }
                return;
            }
            let next = w.get(child.next).start;
            w.trailing(child.end, next);
            w.word(",");
            w.doc.line(true, When::BROKEN);
            if w.is_blank_before(w.next_position(next)) {
                w.doc.line(false, When::BROKEN);
            }
        });
    }

    fn is_array_pattern(&self) -> bool {
        self.is_pattern_above(0)
    }

    fn numbers(&mut self, node: &Node) {
        self.leading(self.get(node.a).start);
        self.group(Group::Fill, |w| {
            w.list(node.a, |w, item, child| {
                w.group(Group::Item, |w| {
                    w.node(item);
                    if child.next == NONE {
                        w.trailing_last(child.end, node.end - 1);
                    } else {
                        w.trailing(child.end, w.get(child.next).start);
                        w.word(",");
                    }
                });
                if child.next != NONE {
                    let position = w.next_position(w.get(child.next).start);
                    let is_blank = w.is_blank_before(position);
                    w.group(Group::Separator, |w| {
                        if is_blank {
                            w.doc.hard_line(true);
                        } else {
                            w.doc.line(true, When::ALWAYS);
                        }
                    });
                }
            });
        });
        self.doc.word_when(",", When::BROKEN);
    }

    /// Whether every item is an array or every item is an object, each with several members.
    fn holds_only_rich_items(&self, first: u32) -> bool {
        let Some(kind @ (Kind::Array | Kind::Object)) = self.kind(first) else {
            return false;
        };
        self.tree.get(first).next != NONE
            && self.tree.list(first).all(|item| {
                let item = self.tree.get(item);
                item.kind == kind && item.a != NONE && self.tree.get(item.a).next != NONE
            })
    }

    pub(super) fn is_numeric(&self, node: &Node) -> bool {
        let is_number = |id: u32| {
            let item = self.tree.get(id);
            let is_signed = item.kind == Kind::Unary
                && matches!(item.op, Token::Plus | Token::Minus)
                && self.is(item.a, Kind::Number);
            let after = match item.next {
                NONE => node.end,
                next => self.tree.get(next).start,
            };
            (item.kind == Kind::Number || is_signed)
                && !self.has_comment_that_blocks_filling(item.end, after)
        };
        node.a != NONE
            && self.tree.get(node.a).next != NONE
            && self.tree.list(node.a).all(is_number)
    }

    fn has_comment_that_blocks_filling(&self, start: u32, end: u32) -> bool {
        self.has_comment_in(start, end) && !self.has_line_comment_in(start, end)
    }

    /// Whether the sole item brings its own brackets, so both pairs can share their lines.
    pub(super) fn hugs_item(&self, node: &Node) -> bool {
        let item = self.tree.get(node.a);
        item.next == NONE
            && matches!(item.kind, Kind::Object | Kind::Array)
            && item.a != NONE
            && !item.has(flag::COMPUTED)
            && !self.has_comment_in(node.start, item.start)
            && !self.has_comment_in(item.end, node.end)
    }
}
