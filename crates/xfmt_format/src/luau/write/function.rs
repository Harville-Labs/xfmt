use super::{Id, Kind, Node, Part, Writer};
use crate::typescript::Group;

impl Writer<'_> {
    pub(super) fn attributes(&mut self, id: Id, are_above: bool) {
        for &attribute in self.tree.children(id) {
            if !self.is(attribute, Node::Attribute) {
                return;
            }
            self.attribute(attribute);
            if are_above {
                self.hard_line(false);
            } else {
                self.space();
            }
        }
    }

    fn attribute(&mut self, id: Id) {
        for part in self.tree.parts(id) {
            match part {
                Part::Node(arguments) => {
                    if self.peek() != Kind::LeftParen {
                        self.space();
                    }
                    self.plain_arguments(arguments);
                }
                Part::Token(_) if self.peek() == Kind::Comma => {
                    self.next();
                    self.space();
                }
                Part::Token(_) => self.next(),
            }
        }
    }

    pub(super) fn function(&mut self, id: Id) {
        self.attributes(id, true);
        let children = self.tree.children(id);
        let body = children[children.len() - 1];
        let name = self
            .tree
            .child(id, Node::FunctionName)
            .map_or(self.tree.tokens_of(body).start - 1, |name| {
                self.tree.tokens_of(name).start
            });
        self.words(name);
        self.until(self.tree.tokens_of(body).start);
        self.body(body);
    }

    pub(super) fn type_function(&mut self, id: Id) {
        let body = self.tree.children(id)[0];
        self.words(self.tree.tokens_of(body).start - 1);
        self.next();
        self.body(body);
    }

    pub(super) fn closure(&mut self, id: Id) {
        self.attributes(id, false);
        self.next();
        let children = self.tree.children(id);
        self.body(children[children.len() - 1]);
    }

    /// Writes everything after the name of a function.
    fn body(&mut self, id: Id) {
        for &child in self.tree.children(id) {
            match self.tree.kind(child) {
                Node::Generics => self.generics(child),
                Node::Parameters => self.parameters(child, Self::parameter),
                Node::ReturnType => {
                    self.next();
                    self.space();
                    self.group(Group::Whole, |w| w.result(w.tree.children(child)[0]));
                }
                _ if self.tree.children(child).is_empty() && !self.has_comment_before_next() => {
                    while self.peek() == Kind::Semicolon {
                        self.skip();
                    }
                    self.space();
                }
                _ => self.block(child),
            }
        }
        self.next();
    }

    fn has_comment_before_next(&self) -> bool {
        self.has_comment_before(self.token().start)
    }

    fn parameter(&mut self, id: Id) {
        self.next();
        self.annotated(id);
    }

    /// Writes a list in parentheses. The table type of a lone parameter shares its lines with them.
    pub(super) fn parameters(&mut self, id: Id, write: fn(&mut Self, Id)) {
        let items = self.tree.children(id);
        let close = self.tree.last(id).start;
        if items.is_empty() {
            return self.empty_brackets(close);
        }
        if let [only] = *items
            && self.holds_table_type(only)
            && !self.has_breaking_comment(id)
        {
            self.next();
            write(self, only);
            return self.next();
        }
        self.group(Group::Fits, |w| {
            w.next();
            w.bracketed(false, close, |w| w.list(items, write));
            w.next();
        });
    }

    /// Writes two brackets with nothing but comments between them.
    pub(super) fn empty_brackets(&mut self, close: u32) {
        self.next();
        if self.has_comment_before(close) {
            self.group(Group::Fits, |w| w.bracketed(false, close, |_| {}));
        }
        self.next();
    }
}
