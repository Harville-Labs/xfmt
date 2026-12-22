use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node, flag},
    },
    Writer,
};

impl Writer<'_> {
    pub(super) fn condition(&mut self, open: &'static str, id: u32) {
        self.word(open);
        self.group(Group::Fits, |w| {
            w.bracketed(When::ALWAYS, |w| {
                w.node(id);
                let end = w.get(id).end;
                let close = w.find_after(end, b")");
                w.trailing_last(end, close);
                w.closing(close);
            });
        });
        self.word(")");
    }

    /// Writes the body of a loop or a branch, on its own line unless it is a block.
    pub(super) fn loop_body(&mut self, id: u32, is_tight: bool) {
        let node = self.get(id);
        match node.kind {
            Kind::Block => {
                self.word(" ");
                self.block_of(id, is_tight);
            }
            Kind::Empty => self.word(";"),
            _ => {
                self.indented(|w| {
                    w.doc.line(true, When::ALWAYS);
                    w.leading_on_own_line(node.start);
                    w.node(id);
                });
            }
        }
    }

    pub(super) fn if_statement(&mut self, id: u32, node: &Node) {
        let depth = self.path.len();
        let (mut at, mut current) = (id, *node);
        loop {
            if at != id {
                self.path.push(at);
            }
            self.group(Group::Fits, |w| {
                w.condition("if (", current.a);
                w.loop_body(current.b, false);
                if current.c != NONE && w.ends_with_line_comment(current.b) {
                    w.doc.break_parent();
                }
            });
            if current.c == NONE {
                break;
            }
            let consequent = self.get(current.b);
            let next = self.get(current.c);
            let else_at = self.find_after(consequent.end, b"else");
            let breaks = consequent.kind != Kind::Block || self.has_line_ending_comment(next.start);
            if self.has_comment_before(next.start) {
                let is_after = self.next_comment_start > else_at;
                self.trailing_last(consequent.end, if is_after { next.start } else { else_at });
                self.leftovers(if is_after && next.kind != Kind::If {
                    next.start
                } else {
                    else_at
                });
            }
            if breaks {
                self.doc.hard_line(false);
            } else {
                self.word(" ");
            }
            self.word("else");
            if next.kind != Kind::If {
                self.group(Group::Fits, |w| w.loop_body(current.c, false));
                break;
            }
            self.word(" ");
            self.leading_on_own_line(next.start);
            (at, current) = (current.c, *next);
        }
        self.path.truncate(depth);
    }

    /// Whether a branch that is not a block has a line comment after it.
    fn ends_with_line_comment(&self, id: u32) -> bool {
        let node = self.get(id);
        node.kind != Kind::Block
            && self.pending().is_some_and(|comment| {
                !comment.is_block
                    && self
                        .slice(node.end, comment.start.max(node.end))
                        .trim_ascii()
                        .is_empty()
                    && comment.start >= node.end
                    && !self.starts_line(comment.start)
            })
    }

    pub(super) fn for_statement(&mut self, node: &Node) {
        let parts = [node.a, node.b, node.c];
        if parts.iter().all(|&part| part == NONE) {
            self.group(Group::Fits, |w| {
                w.word("for (;;)");
                w.loop_body(node.d, true);
            });
            return;
        }
        self.doc.open(Group::Fits);
        self.word("for (");
        self.group(Group::Fits, |w| {
            w.bracketed(When::ALWAYS, |w| {
                w.node(node.a);
                w.word(";");
                w.for_part(node.b);
                w.word(";");
                if node.c == NONE {
                    w.doc.word_when(" ", When::FLAT);
                } else {
                    w.for_part(node.c);
                }
            });
        });
        self.word(")");
        self.comment_before_block(node.d);
        self.loop_body(node.d, true);
        self.doc.close();
    }

    /// Writes the comments between the head of a `for` and its body on the line of the head.
    pub(super) fn comment_before_block(&mut self, body: u32) {
        let body = self.get(body);
        if body.kind == Kind::Block && !self.has_line_ending_comment(body.start) {
            self.leftovers(body.start);
        }
    }

    fn for_part(&mut self, id: u32) {
        self.doc.line(true, When::ALWAYS);
        self.node(id);
    }

    pub(super) fn for_each(&mut self, node: &Node) {
        self.doc.open(Group::Fits);
        self.word(if node.has(flag::ASYNC) {
            "for await ("
        } else {
            "for ("
        });
        self.node(node.a);
        self.word(if node.kind == Kind::ForOf {
            " of "
        } else {
            " in "
        });
        self.node(node.b);
        self.word(")");
        self.comment_before_block(node.c);
        self.loop_body(node.c, false);
        self.doc.close();
    }

    pub(super) fn switch(&mut self, node: &Node) {
        self.condition("switch (", node.a);
        self.word(" {");
        if node.b == NONE {
            if self.has_comment_before(node.end) {
                self.indented(|w| w.closing(node.end));
            }
        } else {
            self.indented(|w| {
                w.doc.hard_line(false);
                w.list(node.b, |w, item, child| {
                    w.line_node(item);
                    if child.next != NONE {
                        let next = w.get(child.next).start;
                        let position = w.next_position(next);
                        w.doc.hard_line(w.is_blank_before(position));
                    }
                });
                w.closing(node.end - 1);
            });
        }
        self.doc.hard_line(false);
        self.word("}");
    }

    pub(super) fn case(&mut self, node: &Node) {
        if node.a == NONE {
            self.word("default:");
        } else {
            self.word("case ");
            self.node(node.a);
            let end = self.get(node.a).end;
            if self.has_comment_before(node.end) {
                self.trailing_last(end, self.find_after(end, b":"));
            }
            self.word(":");
        }
        if node.b == NONE {
            let next = if node.next == NONE {
                node.end
            } else {
                self.get(node.next).start
            };
            return self.trailing(node.end, next);
        }
        let first = self.get(node.b);
        let is_block = first.kind == Kind::Block && first.next == NONE;
        if self.has_line_ending_comment(first.start) {
            self.trailing(node.end, first.start);
        }
        if is_block && !self.has_comment_before(first.start) {
            self.word(" ");
            self.node(node.b);
            if node.next != NONE {
                self.trailing(first.end, self.get(node.next).start);
            }
            return;
        }
        let limit = if node.next == NONE {
            self.ancestor(0)
                .map_or(node.end, |(_, switch)| switch.end - 1)
        } else {
            self.get(node.next).start
        };
        self.indented(|w| {
            w.doc.hard_line(false);
            let last = w.tree.list(node.b).last().unwrap_or(node.b);
            let end = w.get(last).end;
            let rest = &w.source[end as usize..];
            let line = memchr::memchr(b'\n', rest).unwrap_or(rest.len()) as u32;
            w.statements(node.b, limit.min(end + line));
        });
    }

    pub(super) fn try_statement(&mut self, node: &Node) {
        self.word("try ");
        self.block_of(node.a, false);
        if node.b != NONE {
            let handler = self.get(node.b);
            self.word(" ");
            if self.has_comment_before(handler.start)
                && !self.has_line_ending_comment(handler.start)
            {
                self.leading(handler.start);
            }
            self.word(if handler.a == NONE { "catch" } else { "catch " });
            self.path.push(node.b);
            if handler.a != NONE {
                let body = self.get(handler.c).start;
                let write = |w: &mut Self| {
                    w.word("(");
                    w.node(handler.a);
                    w.annotation(handler.b);
                    w.word(")");
                };
                if self.has_comment_in(handler.start, body) {
                    write(self);
                } else {
                    self.postponing(write);
                }
            }
            self.comment_before_block(handler.c);
            self.word(" ");
            self.block_of(handler.c, node.c == NONE);
            self.path.pop();
        }
        if node.c != NONE {
            self.word(" finally ");
            self.block_of(node.c, false);
        }
    }
}
