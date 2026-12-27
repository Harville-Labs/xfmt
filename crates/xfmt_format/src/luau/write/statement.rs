use super::{Id, Kind, Node, Writer};
use crate::typescript::{BROKEN, Group, When};

pub(super) const IGNORE: &[u8] = b"stylua: ignore";
const IGNORE_START: &[u8] = b"stylua: ignore start";
const IGNORE_END: &[u8] = b"stylua: ignore end";

impl Writer<'_> {
    /// Writes one of the statements of a block, or several that a comment asks to leave alone.
    /// Returns the index of the next one.
    pub(super) fn statement(&mut self, statements: &[Id], at: usize, close: u32) -> usize {
        let id = statements[at];
        let start = self.tree.first(id).start;
        let switch = self.switch_before(start);
        if let Some(comment) = switch.filter(|&at| self.marker(at) == IGNORE_START) {
            return self.untouched_statements(statements, at, comment, close);
        }
        let tokens = self.tree.tokens_of(id);
        if switch.is_some_and(|at| self.marker(at) == IGNORE) {
            self.untouched(tokens.end);
        } else {
            self.whole_statement(id);
        }
        let next = statements
            .get(at + 1)
            .map(|&next| self.tree.first(next).kind);
        while self.peek() == Kind::Semicolon {
            self.skip();
            if self.peek() != Kind::Semicolon && next == Some(Kind::LeftParen) {
                self.word(";");
            }
        }
        at + 1
    }

    /// The text of a comment without its dashes.
    pub(super) fn marker(&self, comment: usize) -> &[u8] {
        let text = self.comments()[comment].text(self.source);
        text.strip_prefix(b"--").unwrap_or(text).trim_ascii()
    }

    /// The last comment before `start` that switches formatting off.
    pub(super) fn switch_before(&self, start: u32) -> Option<usize> {
        let comments = self.comments()[self.next_comment..].iter();
        let count = comments.take_while(|comment| comment.start < start).count();
        (self.next_comment..self.next_comment + count)
            .rev()
            .find(|&at| matches!(self.marker(at), IGNORE | IGNORE_START))
    }

    /// Copies everything from one comment up to the one that switches formatting on again.
    fn untouched_statements(
        &mut self,
        statements: &[Id],
        at: usize,
        comment: usize,
        close: u32,
    ) -> usize {
        let from = self.comments()[comment];
        self.leading(from.start);
        let mut ends = (comment..self.comments().len())
            .filter(|&at| self.comments()[at].start < close && self.marker(at) == IGNORE_END);
        let off = ends.next().map(|at| self.comments()[at]);
        let mut next = at;
        while next < statements.len()
            && off.is_none_or(|off| self.tree.first(statements[next]).start < off.start)
        {
            next += 1;
        }
        let last = self.tree.last(statements[next.max(at + 1) - 1]).end;
        let end = off.map_or(last, |off| off.end.max(last));
        while self.token().start < end && self.peek() != Kind::Eof {
            self.skip();
        }
        while self.has_comment_before(end) {
            self.next_comment += 1;
        }
        self.doc.long_text(self.source, from.start, end);
        self.after_text();
        while self.peek() == Kind::Semicolon {
            self.skip();
        }
        next.max(at + 1)
    }

    /// Writes a block on lines of its own.
    pub(super) fn block(&mut self, id: Id) {
        let statements = self.tree.children(id);
        let mut close = self.tree.tokens[self.tree.tokens_of(id).end as usize].start;
        self.trailing();
        while self.peek() == Kind::Semicolon {
            self.skip();
        }
        self.indented(When::ALWAYS, |w| {
            let mut at = 0;
            while at < statements.len() {
                let start = w.tree.first(statements[at]).start;
                w.trailing();
                let is_blank = at > 0 && w.is_blank_before(w.next_position(start));
                w.hard_line(is_blank);
                at = w.statement(statements, at, close);
            }
            w.trailing();
            if matches!(w.peek(), Kind::Else | Kind::Elseif) {
                close = w.start_of_else(close);
            }
            if w.has_comment_before(close) {
                let is_blank = !statements.is_empty() && w.is_blank_before(w.next_position(close));
                w.hard_line(is_blank);
                w.closing(close);
            }
        });
        let next = self.token().start;
        while self.has_comment_before(next) {
            let is_blank = self.is_blank_before(self.next_position(next));
            self.hard_line(is_blank && !statements.is_empty());
            self.own_comment();
        }
        self.hard_line(false);
    }

    fn whole_statement(&mut self, id: Id) {
        let children = self.tree.children(id);
        match self.tree.kind(id) {
            Node::Local | Node::Assignment => self.assignment(id),
            Node::Update => {
                self.expression(children[0]);
                self.space();
                self.next();
                self.assigned(children[1]);
            }
            Node::LocalFunction | Node::Function => self.function(id),
            Node::TypeFunction => self.type_function(id),
            Node::TypeAlias => self.type_alias(id),
            Node::If => {
                for &clause in children {
                    self.next();
                    if let [condition, block] = *self.tree.children(clause) {
                        self.condition(condition);
                        self.block(block);
                    } else {
                        self.block(self.tree.children(clause)[0]);
                    }
                }
                self.next();
            }
            Node::While => {
                self.next();
                self.condition(children[0]);
                self.block(children[1]);
                self.next();
            }
            Node::Do => {
                self.next();
                self.block(children[0]);
                self.next();
            }
            Node::Repeat => {
                self.next();
                self.block(children[0]);
                self.next();
                self.space();
                self.without_parentheses(children[1]);
            }
            Node::NumericFor | Node::GenericFor => {
                self.next();
                self.space();
                self.bindings(children[0]);
                self.space();
                self.next();
                self.space();
                self.flat_values(children[1]);
                self.space();
                self.next();
                self.block(children[2]);
                self.next();
            }
            Node::Return => {
                self.next();
                if let Some(&values) = children.first() {
                    self.space();
                    self.returned(values);
                }
            }
            Node::CallStatement => self.expression(children[0]),
            Node::Goto => {
                self.next();
                self.space();
                self.next();
            }
            _ => self.until(self.tree.tokens_of(id).end),
        }
    }

    fn assignment(&mut self, id: Id) {
        let children = self.tree.children(id);
        self.words(self.tree.tokens_of(children[0]).start);
        if self.is(id, Node::Local) {
            self.bindings(children[0]);
        } else {
            self.flat_values(children[0]);
        }
        let Some(&values) = children.get(1) else {
            return;
        };
        self.space();
        self.next();
        match *self.tree.children(values) {
            [value] => self.assigned(value),
            ref values => self.assigned_list(values),
        }
    }

    fn assigned_list(&mut self, values: &[Id]) {
        if values.iter().any(|&value| self.is_multiline(value)) {
            self.space();
            return self.hanging_values(values);
        }
        self.group(Group::Fits, |w| {
            w.indented(When::BROKEN, |w| {
                w.line(true, When::BROKEN);
                w.group(Group::Fits, |w| w.list(values, Self::expression));
            });
        });
    }

    fn returned(&mut self, values: Id) {
        match *self.tree.children(values) {
            [value] => self.expression(value),
            ref values => self.hanging_values(values),
        }
    }

    /// Writes values that start on this line, and go on below if they don't fit.
    fn hanging_values(&mut self, values: &[Id]) {
        let id = self.doc.open(Group::Hugging);
        self.indented(When::BROKEN, |w| {
            w.list(values, |w, value| w.hugged(id, value, w.can_hug(value)));
        });
        self.doc.close();
    }

    fn flat_values(&mut self, values: Id) {
        for (index, &value) in self.tree.children(values).iter().enumerate() {
            if index > 0 {
                self.comma();
                self.space();
            }
            self.expression(value);
        }
    }

    pub(super) fn bindings(&mut self, id: Id) {
        if self.is(id, Node::Binding) {
            return self.binding(id);
        }
        let bindings = self.tree.children(id);
        self.group(Group::Fits, |w| {
            w.indented(When::BROKEN, |w| w.list(bindings, Self::binding));
        });
    }

    fn binding(&mut self, id: Id) {
        self.next();
        if self.peek() == Kind::Less {
            self.space();
        }
        self.annotated(id);
    }

    /// Writes the rest of a name or a parameter with its type.
    pub(super) fn annotated(&mut self, id: Id) {
        let end = self.tree.tokens_of(id).end;
        if let Some(&annotation) = self.tree.children(id).first() {
            self.next();
            self.space();
            self.type_(annotation);
        }
        self.until(end);
    }

    /// Writes a condition and the word after it.
    fn condition(&mut self, id: Id) {
        let inner = self.tree.without_parentheses(id);
        let is_binary = self.is(inner, Node::Binary);
        let word = self.tree.tokens[self.tree.tokens_of(id).end as usize].start;
        let has_comment = self.has_breaking_comment_before(self.tree.first(inner).start)
            || self.has_comment_in(self.tree.last(inner).end, word);
        let kind = if is_binary || has_comment {
            Group::Fits
        } else {
            Group::Wrapper
        };
        let group = self.doc.open(kind);
        let when = When::group(group, BROKEN);
        self.indented(when, |w| {
            w.line(true, when);
            w.open_parentheses(id, inner);
            if is_binary {
                w.binary(inner, false);
            } else {
                w.expression(inner);
            }
            w.close_parentheses();
            w.closing(w.token().start);
        });
        self.line(true, when);
        self.doc.close();
        self.next();
    }

    fn open_parentheses(&mut self, id: Id, inner: Id) {
        let first = self.tree.tokens_of(inner).start;
        for _ in self.tree.tokens_of(id).start..first {
            self.skip();
        }
    }

    /// Leaves out the parentheses after an expression that stands alone.
    fn close_parentheses(&mut self) {
        while self.peek() == Kind::RightParen {
            self.skip();
        }
    }

    fn without_parentheses(&mut self, id: Id) {
        let inner = self.tree.without_parentheses(id);
        self.open_parentheses(id, inner);
        self.expression(inner);
        if inner != id {
            self.close_parentheses();
        }
    }
}
