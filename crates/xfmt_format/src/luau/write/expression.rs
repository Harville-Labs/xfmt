use super::{super::quotes, Id, Kind, Node, Writer};
use crate::typescript::{BROKEN, Group, When};

impl Writer<'_> {
    pub(super) fn expression(&mut self, id: Id) {
        self.leading(self.token().start);
        match self.tree.kind(id) {
            Node::Literal => self.literal(),
            Node::Template => self.template(id),
            Node::Closure => self.closure(id),
            Node::Table => self.table(id),
            Node::Binary => self.binary(id, true),
            Node::Unary => self.unary(id),
            Node::Parenthesized => self.parenthesized(id),
            Node::IfExpression => self.if_expression(id),
            Node::Cast => {
                let children = self.tree.children(id);
                self.expression(children[0]);
                self.space();
                self.next();
                self.space();
                self.group(Group::Whole, |w| w.type_(children[1]));
            }
            Node::Chain => self.chain(id),
            Node::Capture => self.capture(id),
            _ => self.next(),
        }
    }

    /// Writes a text and the values in it, none of which breaks because the line gets too long.
    fn template(&mut self, id: Id) {
        self.next();
        for &value in self.tree.children(id) {
            let is_table = self.peek() == Kind::LeftBrace;
            if is_table {
                self.space();
            }
            self.doc.unlimited();
            self.group(Group::Whole, |w| w.expression(value));
            self.trailing();
            self.doc.limited();
            if is_table {
                self.space();
            }
            self.next();
        }
    }

    pub(super) fn literal(&mut self) {
        let token = self.token();
        let text = token.text(self.source);
        match token.kind {
            Kind::String if !quotes::is_settled(text) && !text.contains(&b'\n') => {
                self.next_as(quotes::write);
            }
            Kind::Number if text.starts_with(b".") => self.next_as(|text, out| {
                out.push(b'0');
                out.extend_from_slice(text);
            }),
            _ => self.next(),
        }
    }

    fn capture(&mut self, id: Id) {
        let children = self.tree.children(id);
        self.next();
        self.space();
        self.bindings(children[0]);
        self.space();
        self.next();
        self.assigned(children[1]);
    }

    fn unary(&mut self, id: Id) {
        let operator = self.peek();
        self.next();
        if operator == Kind::Not || operator == Kind::Minus && self.peek() == Kind::Minus {
            self.space();
        }
        self.expression(self.tree.children(id)[0]);
    }

    fn parenthesized(&mut self, id: Id) {
        let inner = self.tree.children(id)[0];
        if self.is(inner, Node::Parenthesized) {
            self.skip();
            self.parenthesized(inner);
            return self.skip();
        }
        if !matches!(
            self.tree.kind(inner),
            Node::Binary | Node::IfExpression | Node::Unary
        ) {
            self.next();
            self.expression(inner);
            return self.next();
        }
        self.group(Group::Fits, |w| {
            w.next();
            w.bracketed(false, w.tree.last(id).start, |w| {
                if w.is(inner, Node::Binary) {
                    w.binary(inner, false);
                } else {
                    w.expression(inner);
                }
            });
            w.next();
        });
    }

    fn if_expression(&mut self, id: Id) {
        let children = self.tree.children(id);
        self.doc.open(Group::Fits);
        self.next();
        self.space();
        self.indented(When::BROKEN, |w| w.expression(children[0]));
        self.indented(When::BROKEN, |w| {
            for (index, &child) in children.iter().enumerate().skip(1) {
                if index % 2 == 0 || index == 1 {
                    w.line(true, When::BROKEN);
                } else {
                    w.space();
                }
                w.next();
                w.space();
                w.expression(child);
            }
        });
        self.doc.close();
    }

    /// Whether an expression brings brackets that can share the lines of the code around them.
    pub(super) fn can_hug(&self, id: Id) -> bool {
        match self.tree.kind(id) {
            Node::Table => !self.tree.children(id).is_empty(),
            Node::Cast => self.can_hug(self.tree.children(id)[0]),
            _ => self.is_multiline(id),
        }
    }

    /// Whether an expression always takes more than one line.
    pub(super) fn is_multiline(&self, id: Id) -> bool {
        match self.tree.kind(id) {
            Node::Closure => {
                let body = self.last_child(id);
                let block = self.last_child(body);
                !self.tree.children(block).is_empty() || self.has_comment_around(block)
            }
            Node::Table => self.is_expanded(id),
            Node::Cast => self.is_multiline(self.tree.children(id)[0]),
            Node::Literal => {
                let token = self.tree.first(id);
                token.kind == Kind::LongString && self.has_newline(token.start, token.end)
            }
            _ => false,
        }
    }

    pub(super) fn last_child(&self, id: Id) -> Id {
        let children = self.tree.children(id);
        children[children.len() - 1]
    }

    /// Writes the value after a `=`.
    pub(super) fn assigned(&mut self, id: Id) {
        let start = self.tree.first(id).start;
        if self.has_breaking_comment_before(start) {
            return self.indented(When::ALWAYS, |w| {
                w.hard_line(false);
                w.expression(id);
            });
        }
        if self.stays_beside(id) {
            self.space();
            return self.expression(id);
        }
        let group = self.doc.open(Group::Wrapper);
        let when = When::group(group, BROKEN);
        self.indented(when, |w| {
            w.line(true, when);
            w.expression(id);
        });
        self.doc.close();
    }

    /// Whether a value that is too long breaks inside, and never right after the `=`.
    fn stays_beside(&self, id: Id) -> bool {
        match self.tree.kind(id) {
            Node::Table => self.hugs || self.is_expanded(id),
            Node::Closure | Node::Binary | Node::IfExpression | Node::Literal | Node::Template => {
                true
            }
            Node::Parenthesized | Node::Cast | Node::Unary => {
                self.stays_beside(self.tree.children(id)[0])
            }
            Node::Chain => {
                let link = self.last_child(id);
                matches!(self.tree.kind(link), Node::Call | Node::Method) && {
                    let arguments = self.tree.children(self.last_child(link)).iter();
                    let mut arguments = arguments.rev();
                    arguments.any(|&argument| self.is_multiline(argument))
                }
            }
            _ => self.is_multiline(id),
        }
    }
}
