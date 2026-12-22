use super::{
    super::{
        node::{Kind as Shape, Links, NONE, Node, flag},
        token::Kind,
    },
    Parser,
};

impl Parser<'_, '_> {
    /// Reads an element whose `<` is the current token, and stops on its last `>`.
    pub(super) fn element(&mut self) -> u32 {
        self.nested(Self::element_inner)
    }

    fn element_inner(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let name = self.element_name();
        let types = if self.is(Kind::Less) && self.has_types {
            self.type_arguments()
        } else {
            NONE
        };
        let mut attributes = Links::new();
        while !matches!(self.kind(), Kind::Greater | Kind::Slash | Kind::End) {
            let attribute = self.enclosed(Self::attribute);
            attributes.push(self.tree, attribute);
        }
        let mut node = Node::new(Shape::Element, start, start);
        (node.a, node.b, node.c) = (name, types, attributes.first);
        if self.eat(Kind::Slash) {
            node.flags |= flag::SELF_CLOSING;
        } else {
            node.d = self.children();
            self.bump();
            if !self.is(Kind::Slash) {
                self.fail("a closing tag is missing here");
                return NONE;
            }
            self.bump();
            let nodes = self.tree.nodes.len();
            let closing = self.element_name();
            if self.failed() || self.text_of(closing) != self.text_of(name) {
                self.fail("this tag closes a different element");
                return NONE;
            }
            self.tree.nodes.truncate(nodes);
        }
        if !self.is(Kind::Greater) {
            self.expect(Kind::Greater);
            return NONE;
        }
        node.end = self.lexer.token.end;
        self.tree.add(node)
    }

    fn text_of(&self, id: u32) -> &[u8] {
        if id == NONE {
            return b"";
        }
        let node = self.tree.get(id);
        &self.lexer.source[node.start as usize..node.end as usize]
    }

    fn element_name(&mut self) -> u32 {
        if self.is(Kind::Greater) {
            return NONE;
        }
        let start = self.start();
        loop {
            if !self.is(Kind::Word) {
                self.fail("a tag name is missing here");
                return NONE;
            }
            self.lexer.reread_as_jsx_name();
            let is_joined = matches!(self.lexer.byte(self.lexer.at), b'.' | b':');
            self.bump();
            if !is_joined {
                break;
            }
            self.bump();
        }
        let node = self.node(Shape::Name, start);
        self.tree.add(node)
    }

    fn attribute(&mut self) -> u32 {
        let start = self.start();
        if self.eat(Kind::OpenBrace) {
            self.expect(Kind::Ellipsis);
            let value = self.assignment();
            self.expect(Kind::CloseBrace);
            let mut node = self.node(Shape::Spread, start);
            node.a = value;
            return self.tree.add(node);
        }
        let name = self.element_name();
        let mut value = NONE;
        if self.is(Kind::Assign) {
            self.lexer.next_in_attribute();
            value = match self.kind() {
                Kind::String => self.leaf(Shape::String),
                Kind::OpenBrace => {
                    let id = self.jsx_expression();
                    self.expect(Kind::CloseBrace);
                    id
                }
                Kind::Less => {
                    let id = self.element();
                    self.bump();
                    id
                }
                _ => {
                    self.fail("this attribute is missing its value");
                    NONE
                }
            };
        }
        let mut node = self.node(Shape::Attribute, start);
        (node.a, node.b) = (name, value);
        self.tree.add(node)
    }

    /// Reads `{ ... }` and stops on its `}`.
    fn jsx_expression(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let is_spread = self.is(Kind::Ellipsis);
        let value = if self.is(Kind::CloseBrace) {
            NONE
        } else if is_spread {
            self.enclosed(Self::spread_or_assignment)
        } else {
            self.enclosed(Self::expression)
        };
        if !self.is(Kind::CloseBrace) {
            self.expect(Kind::CloseBrace);
            return NONE;
        }
        let mut node = Node::new(Shape::JsxExpression, start, self.lexer.token.end);
        node.a = value;
        self.tree.add(node)
    }

    /// Reads up to the `<` of the closing tag. A `{" "}` counts as text.
    fn children(&mut self) -> u32 {
        let mut children = Links::new();
        loop {
            let from = self.lexer.at as u32;
            if !self.lexer.jsx_text() {
                return NONE;
            }
            if self.lexer.at as u32 > from {
                let text = Node::new(Shape::JsxText, from, self.lexer.at as u32);
                let text = self.tree.add(text);
                children.push(self.tree, text);
            }
            let is_closing = self.lexer.source[self.lexer.at..].starts_with(b"</");
            let (nodes, comments) = (self.tree.nodes.len(), self.lexer.comments.len());
            self.bump();
            if is_closing {
                return children.first;
            }
            let mut child = if self.is(Kind::OpenBrace) {
                self.nested(Self::jsx_expression)
            } else {
                self.element()
            };
            if self.failed() {
                return NONE;
            }
            let node = *self.tree.get(child);
            let is_space = node.kind == Shape::JsxExpression
                && self.tree.is(node.a, Shape::String)
                && matches!(self.text_of(node.a), b"\" \"" | b"' '")
                && self.lexer.comments.len() == comments;
            if is_space {
                self.tree.nodes.truncate(nodes);
                let mut space = Node::new(Shape::JsxText, node.start, node.end);
                space.op = Kind::String;
                child = self.tree.add(space);
            }
            children.push(self.tree, child);
        }
    }
}
