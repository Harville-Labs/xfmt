use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node},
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
            Kind::Block => self.block(node, false),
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
            _ => self.declaration(node),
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
    pub(super) fn block(&mut self, node: &Node, is_tight: bool) {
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

    pub(super) fn block_of(&mut self, id: u32, is_tight: bool) {
        let node = self.get(id);
        self.path.push(id);
        self.block(node, is_tight);
        self.path.pop();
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
}
