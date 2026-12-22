use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node, flag},
    },
    Writer,
};

impl Writer<'_> {
    pub(super) fn statement(&mut self, id: u32, node: &Node) {
        match node.kind {
            Kind::ExpressionStatement => self.expression_statement(node),
            Kind::Directive => {
                self.directive(node.a);
                self.word(";");
            }
            Kind::Block => self.block(id, node, false),
            Kind::Empty => self.word(";"),
            Kind::If => self.if_statement(id, node),
            Kind::For => self.for_statement(node),
            Kind::ForIn | Kind::ForOf => self.for_each(node),
            Kind::While => {
                self.group(Group::Fits, |w| {
                    w.condition("while (", node.a);
                    w.loop_body(node.b, true);
                });
            }
            Kind::DoWhile => {
                self.group(Group::Fits, |w| {
                    w.word("do");
                    w.loop_body(node.a, true);
                });
                let body = self.get(node.a);
                let has_comment = self.has_comment_before(self.get(node.b).start);
                if has_comment {
                    self.trailing_last(body.end, self.find_after(body.end, b"while"));
                    self.leftovers(self.find_after(body.end, b"while"));
                }
                if body.kind == Kind::Block && !has_comment {
                    self.word(" ");
                } else {
                    self.doc.hard_line(false);
                }
                self.condition("while (", node.b);
                self.word(";");
            }
            Kind::With => {
                self.group(Group::Fits, |w| {
                    w.condition("with (", node.a);
                    w.loop_body(node.b, true);
                });
            }
            Kind::Return => self.jump("return", node),
            Kind::Throw => self.jump("throw", node),
            Kind::Break | Kind::Continue => {
                self.word(if node.kind == Kind::Break {
                    "break"
                } else {
                    "continue"
                });
                if node.a != NONE {
                    self.word(" ");
                    self.node(node.a);
                }
                self.word(";");
            }
            Kind::Labeled => {
                self.node(node.a);
                if self.is(node.b, Kind::Empty) {
                    return self.word(":;");
                }
                self.word(": ");
                self.node(node.b);
            }
            Kind::Switch => self.switch(node),
            Kind::Case => self.case(node),
            Kind::Try => self.try_statement(node),
            Kind::Debugger => self.word("debugger;"),
            _ => self.declaration(id, node),
        }
    }

    fn expression_statement(&mut self, node: &Node) {
        let is_default = self.parent_kind() == Some(Kind::ExportDefault);
        if self.is(node.a, Kind::String) && !is_default {
            self.word("(");
            self.node(node.a);
            return self.word(");");
        }
        let head = self.leftmost(node.a);
        let needs_wrap = match self.kind(head) {
            Some(Kind::Function | Kind::Class) => true,
            Some(Kind::Object | Kind::Assignment) => !is_default && !self.is_plain_head(head),
            _ => false,
        };
        self.wrapped_head = if needs_wrap { head } else { NONE };
        self.node(node.a);
        self.semicolon(node);
    }

    /// Ends a statement, after the comments that come before its semicolon.
    pub(super) fn semicolon(&mut self, node: &Node) {
        let start = self.next_comment_start;
        if start < node.end && !self.starts_line(start) {
            self.trailing_last(start, node.end);
        }
        self.word(";");
    }

    /// Whether an assignment starts without an object pattern.
    fn is_plain_head(&self, head: u32) -> bool {
        let node = self.tree.get(head);
        node.kind == Kind::Assignment && !self.is(node.a, Kind::Object)
    }

    /// Writes the statements of a block or a file up to `end`, with what separates them.
    pub(super) fn statements(&mut self, first: u32, end: u32) {
        self.list(first, |w, item, node| {
            w.line_node(item);
            let statement_end = node.end;
            w.leftovers(statement_end);
            if node.next == NONE {
                w.trailing_last(statement_end, end);
                return;
            }
            let next = w.get(node.next).start;
            w.trailing(statement_end, next);
            let position = w.next_position(next);
            w.doc.hard_line(w.is_blank_before(position));
        });
    }

    /// Writes one statement and the comments around it, or only comments for `NONE`.
    pub(crate) fn top_level_statement(&mut self, id: u32, next: u32) {
        self.doc.clear();
        if id == NONE {
            return self.dangling(next);
        }
        let node = self.tree.get(id);
        self.line_node(id);
        self.leftovers(node.end);
        if node.next == NONE {
            self.trailing_last(node.end, next);
        } else {
            self.trailing(node.end, next);
        }
    }

    /// Writes `{ ... }`. An empty block closes on the next line when `is_tight` is not set.
    pub(super) fn block(&mut self, _id: u32, node: &Node, is_tight: bool) {
        let is_tight = is_tight
            || matches!(
                self.parent_kind(),
                Some(
                    Kind::Function
                        | Kind::ArrowFunction
                        | Kind::Method
                        | Kind::StaticBlock
                        | Kind::Module
                )
            );
        if node.a == NONE {
            if is_tight || self.has_comment_before(node.end) {
                return self.empty("{", "}", node.end);
            }
            self.word("{");
            self.doc.hard_line(false);
            return self.word("}");
        }
        self.word("{");
        self.indented(|w| {
            w.doc.hard_line(false);
            w.statements(node.a, node.end - 1);
            w.closing(node.end - 1);
        });
        self.doc.hard_line(false);
        self.word("}");
    }

    fn block_of(&mut self, id: u32, is_tight: bool) {
        let node = self.get(id);
        self.path.push(id);
        self.block(id, &node, is_tight);
        self.path.pop();
    }

    fn condition(&mut self, open: &'static str, id: u32) {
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
    fn loop_body(&mut self, id: u32, is_tight: bool) {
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

    fn if_statement(&mut self, id: u32, node: &Node) {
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
            (at, current) = (current.c, next);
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

    fn for_statement(&mut self, node: &Node) {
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
    fn comment_before_block(&mut self, body: u32) {
        let body = self.get(body);
        if body.kind == Kind::Block && !self.has_line_ending_comment(body.start) {
            self.leftovers(body.start);
        }
    }

    fn for_part(&mut self, id: u32) {
        self.doc.line(true, When::ALWAYS);
        self.node(id);
    }

    fn for_each(&mut self, node: &Node) {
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

    fn jump(&mut self, word: &'static str, node: &Node) {
        self.word(word);
        if node.a != NONE {
            self.word(" ");
            self.jump_value(node.a, node.end);
        }
        self.semicolon(node);
    }

    fn jump_value(&mut self, id: u32, end: u32) {
        let node = self.get(id);
        let start = self.first_piece_start(id);
        let breaks_line = self.has_comment_before(start)
            && self
                .comments_until(start)
                .any(|comment| !comment.is_block || self.has_newline(comment.start, start));
        if breaks_line && node.kind != Kind::Element || self.has_comment_line_in_chain(id) {
            self.word("(");
            self.indented(|w| {
                w.doc.hard_line(false);
                w.leading_on_own_line(start);
                w.node(id);
                w.trailing_last(node.end, end);
            });
            self.doc.hard_line(false);
            return self.word(")");
        }
        if node.kind == Kind::Sequence && !self.has_comment_before(node.start) {
            self.word("(");
            self.group(Group::Fits, |w| {
                w.bracketed(When::ALWAYS, |w| w.unwrapped(id));
            });
            return self.word(")");
        }
        if node.kind != Kind::Binary {
            return self.node(id);
        }
        self.group(Group::Fits, |w| {
            w.doc.word_when("(", When::BROKEN);
            w.bracketed(When::ALWAYS, |w| {
                w.node(id);
                w.trailing_last(node.end, end);
            });
            w.doc.word_when(")", When::BROKEN);
        });
    }

    /// Whether a comment has a line of its own between the links of a chain of calls.
    fn has_comment_line_in_chain(&self, id: u32) -> bool {
        let mut node = self.get(id);
        if !self.has_comment_before(node.end) {
            return false;
        }
        while matches!(
            node.kind,
            Kind::Member | Kind::Call | Kind::NonNull | Kind::Index
        ) {
            let object = self.get(node.a);
            if node.kind == Kind::Member {
                let name = self.get(node.b).start;
                let mut comments = self.comments_until(name);
                if comments
                    .any(|comment| comment.start >= object.end && self.starts_line(comment.start))
                {
                    return true;
                }
            }
            node = object;
        }
        false
    }

    fn switch(&mut self, node: &Node) {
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

    fn case(&mut self, node: &Node) {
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

    fn try_statement(&mut self, node: &Node) {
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
