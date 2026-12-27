use super::{Id, Kind, Node, Writer};
use crate::typescript::{Group, When};

impl Writer<'_> {
    pub(super) fn type_alias(&mut self, id: Id) {
        let children = self.tree.children(id);
        let type_ = self.last_child(id);
        while self.token().start < self.tree.first(children[0]).start
            && !matches!(self.peek(), Kind::Less | Kind::Assign)
        {
            self.next();
            if self.peek() == Kind::Name {
                self.space();
            }
        }
        if children.len() > 1 {
            self.generics(children[0]);
        }
        self.space();
        self.next();
        let is_long_union = matches!(self.tree.kind(type_), Node::Union | Node::Intersection)
            && !(self.tree.children(type_).len() == 2
                && (self.is_table_type(self.last_child(type_))
                    || self.starts_with_open_table(type_)));
        if is_long_union || self.has_breaking_comment_before(self.tree.first(type_).start) {
            self.group(Group::Fits, |w| {
                w.indented(When::BROKEN, |w| {
                    w.line(true, When::BROKEN);
                    w.members(type_);
                });
            });
        } else {
            self.space();
            self.type_(type_);
        }
    }

    /// Whether a type starts with a table that the source has on several lines.
    fn starts_with_open_table(&self, id: Id) -> bool {
        let first = self.tree.children(id)[0];
        self.is(first, Node::TypeTable) && self.is_expanded(first)
    }

    pub(super) fn generics(&mut self, id: Id) {
        self.angled(id, |w, generic| {
            let default = w.tree.children(generic).first();
            let end = w.tree.tokens_of(generic).end;
            let Some(&default) = default else {
                return w.until(end);
            };
            w.until(w.tree.tokens_of(default).start - 1);
            w.space();
            w.next();
            w.space();
            w.type_(default);
        });
    }

    pub(super) fn type_arguments(&mut self, id: Id) {
        self.angled(id, Self::type_);
    }

    fn angled(&mut self, id: Id, write: impl FnMut(&mut Self, Id)) {
        let items = self.tree.children(id);
        let close = self.tree.last(id).start;
        if items.is_empty() {
            return self.empty_brackets(close);
        }
        if let [only] = *items
            && self.is_table_type(only)
        {
            self.next();
            self.type_(only);
            return self.next();
        }
        self.group(Group::Fits, |w| {
            w.next();
            w.bracketed(false, close, |w| match *items {
                [only] if matches!(w.tree.kind(only), Node::Union | Node::Intersection) => {
                    w.members(only);
                }
                _ => w.list(items, write),
            });
            w.next();
        });
    }

    pub(super) fn is_table_type(&self, id: Id) -> bool {
        match self.tree.kind(id) {
            Node::TypeTable => !self.tree.children(id).is_empty(),
            Node::Optional => self.is_table_type(self.tree.children(id)[0]),
            _ => false,
        }
    }

    /// Whether the type of a parameter is a table.
    pub(super) fn holds_table_type(&self, id: Id) -> bool {
        let type_ = match self.tree.kind(id) {
            Node::Parameter | Node::NamedType => self.tree.children(id).first().copied(),
            _ => Some(id),
        };
        type_.is_some_and(|type_| {
            self.is_table_type(type_)
                && (self.hugs || self.is(type_, Node::TypeTable) && self.is_expanded(type_))
        })
    }

    pub(super) fn property(&mut self, id: Id) {
        let children = self.tree.children(id);
        if matches!(self.token().text(self.source), b"read" | b"write")
            && self.tree.tokens[self.next_token as usize + 1].kind != Kind::Colon
        {
            self.next();
            self.space();
        }
        self.next();
        if let [key, _] = *children {
            let is_long = self.peek() == Kind::LongString;
            if is_long {
                self.space();
            }
            self.type_(key);
            if is_long {
                self.space();
            }
            self.next();
        }
        self.next();
        self.space();
        self.type_(self.last_child(id));
    }

    pub(super) fn type_(&mut self, id: Id) {
        self.leading(self.token().start);
        let children = self.tree.children(id);
        match self.tree.kind(id) {
            Node::TypeLiteral => self.literal(),
            Node::Typeof => {
                self.next();
                self.next();
                self.expression(children[0]);
                self.next();
            }
            Node::TypeTable => self.table(id),
            Node::TypeName => match children.first() {
                Some(&arguments) => {
                    self.until(self.tree.tokens_of(arguments).start);
                    self.type_arguments(arguments);
                }
                None => self.until(self.tree.tokens_of(id).end),
            },
            Node::FunctionType => self.function_type(children),
            Node::NamedType => {
                self.next();
                self.next();
                self.space();
                self.type_(children[0]);
            }
            Node::TypePack => self.parameters(id, Self::type_),
            Node::TypeParenthesized => {
                self.next();
                if matches!(
                    self.tree.kind(children[0]),
                    Node::Union | Node::Intersection
                ) {
                    self.group(Group::Fits, |w| {
                        w.bracketed(false, w.tree.last(id).start, |w| w.members(children[0]));
                    });
                } else {
                    self.type_(children[0]);
                }
                self.next();
            }
            Node::Variadic => {
                self.next();
                match children.first() {
                    Some(&item) => self.type_(item),
                    None => self.next(),
                }
            }
            Node::TypeItem => {
                self.next();
                self.space();
                self.type_(children[0]);
            }
            Node::Optional => {
                self.type_(children[0]);
                self.next();
            }
            Node::Union | Node::Intersection => self.union(id),
            _ => self.until(self.tree.tokens_of(id).end),
        }
    }

    fn function_type(&mut self, children: &[Id]) {
        for &child in children {
            match self.tree.kind(child) {
                Node::Generics => self.generics(child),
                Node::TypeParameters => {
                    self.parameters(child, Self::type_);
                    self.space();
                    self.next();
                    self.space();
                }
                _ => self.group(Group::Whole, |w| w.result(child)),
            }
        }
    }

    /// Writes the type that a function returns, without parentheses that add nothing.
    pub(super) fn result(&mut self, id: Id) {
        if self.tree.has_loose_parentheses(id) && !self.has_comment_in_node(id) {
            self.skip();
            self.type_(self.tree.children(id)[0]);
            self.skip();
        } else {
            self.type_(id);
        }
    }

    /// Writes a union in the middle of a line. A table at its end shares its brackets.
    fn union(&mut self, id: Id) {
        let members = self.tree.children(id);
        let last = members[members.len() - 1];
        self.skip_leading_operator(id);
        let group = self.doc.open(Group::Hugging);
        self.indented(When::BROKEN, |w| {
            for (index, &member) in members.iter().enumerate() {
                if index > 0 {
                    w.line(true, When::BROKEN);
                    w.next();
                    w.space();
                }
                let is_target = w.is_table_type(member) && (member == last || index == 0);
                let kind = if is_target {
                    Group::Target
                } else {
                    Group::FlatInHug(group)
                };
                w.group(kind, |w| w.type_(member));
            }
        });
        self.doc.close();
    }

    fn skip_leading_operator(&mut self, id: Id) {
        if self.tree.token_of(id, self.peek()).is_some() {
            self.skip();
        }
    }

    /// Writes a union on lines of its own, with a member on each once the group around it breaks.
    fn members(&mut self, id: Id) {
        if !matches!(self.tree.kind(id), Node::Union | Node::Intersection) {
            return self.type_(id);
        }
        if self.tree.token_of(id, self.peek()).is_some() {
            let operator = if self.is(id, Node::Union) { "| " } else { "& " };
            self.leading(self.token().start);
            self.doc.word_when(operator, When::BROKEN);
            self.skip();
        }
        for (index, &member) in self.tree.children(id).iter().enumerate() {
            if index > 0 {
                self.line(true, When::BROKEN);
                self.next();
                self.space();
            }
            self.type_(member);
        }
    }
}
