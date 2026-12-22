use super::{
    super::{
        node::{Kind as Shape, Links, NONE, Node, flag},
        pieces::Kind as Mark,
        token::{Kind, Word},
    },
    Parser,
};

impl Parser<'_, '_> {
    pub(super) fn primary(&mut self) -> u32 {
        match self.kind() {
            Kind::Word => self.word_expression(),
            Kind::OpenParen => self.nested(Self::parentheses),
            Kind::String => self.leaf(Shape::String),
            Kind::Number => self.leaf(Shape::Number),
            Kind::Private => self.leaf(Shape::Private),
            Kind::OpenBracket => self.array(),
            Kind::OpenBrace => self.object(),
            Kind::Template => self.template(Self::expression),
            Kind::Slash | Kind::SlashAssign => {
                self.lexer.reread_as_regex();
                self.leaf(Shape::Regex)
            }
            Kind::Less if self.has_jsx => self.arrow_or_element(),
            Kind::At => {
                let decorators = self.decorators();
                self.class(decorators, 0)
            }
            _ => {
                self.fail("an expression is missing here");
                NONE
            }
        }
    }

    fn word_expression(&mut self) -> u32 {
        match self.word() {
            Word::Function => self.function(0),
            Word::Class => self.class(NONE, 0),
            Word::New => self.nested(Self::construct),
            Word::Async => self.async_expression(),
            Word::Import => self.leaf(Shape::Name),
            word if word.is_reserved() => {
                self.fail("a keyword is where an expression should be");
                NONE
            }
            _ => {
                let name = self.leaf(Shape::Name);
                if self.is(Kind::Arrow) && !self.after_newline() {
                    return self.arrow_from_name(name, 0);
                }
                name
            }
        }
    }

    pub(super) fn array(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let mut items = Links::new();
        while !matches!(self.kind(), Kind::CloseBracket | Kind::End) {
            if self.is(Kind::Comma) {
                let hole = self
                    .tree
                    .add(Node::new(Shape::Hole, self.start(), self.start()));
                items.push(self.tree, hole);
                self.bump();
                continue;
            }
            let item = self.enclosed(Self::spread_or_assignment);
            items.push(self.tree, item);
            let has_comma = self.eat(Kind::Comma);
            if self.is(Kind::CloseBracket) {
                self.optional(Mark::Comma, b",");
            }
            if !has_comma {
                break;
            }
        }
        self.expect(Kind::CloseBracket);
        let mut node = self.node(Shape::Array, start);
        node.a = items.first;
        self.tree.add(node)
    }

    pub(super) fn object(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let opened = self.opened();
        let first = self.items(Kind::CloseBrace, |p| {
            p.enclosed(|p| p.nested(Self::object_member))
        });
        let mut node = self.node(Shape::Object, start);
        node.a = first;
        node.flags |= opened;
        self.tree.add(node)
    }

    /// Whether the first item after an opening brace starts its own line, which layout follows.
    pub(super) fn opened(&mut self) -> u32 {
        let brace = self.lexer.pieces.after_last_token().saturating_sub(1);
        self.lexer.pieces.change(brace, Mark::Opening);
        self.starts_line()
    }

    pub(super) fn starts_line(&self) -> u32 {
        if self.after_newline() && !self.is(Kind::CloseBrace) {
            flag::OPENED
        } else {
            0
        }
    }

    fn object_member(&mut self) -> u32 {
        if self.is(Kind::Ellipsis) {
            return self.spread_or_assignment();
        }
        let start = self.start();
        let mut flags = 0;
        while matches!(self.word(), Word::Async | Word::Get | Word::Set) && self.modifies_key() {
            flags |= match self.word() {
                Word::Async => flag::ASYNC,
                Word::Get => flag::GET,
                _ => flag::SET,
            };
            self.bump();
        }
        if self.eat(Kind::Star) {
            flags |= flag::GENERATOR;
        }
        let is_name = self.is(Kind::Word);
        let key = self.key(&mut flags);
        if matches!(self.kind(), Kind::OpenParen | Kind::Less) {
            return self.method(start, key, flags, NONE);
        }
        if flags & !flag::COMPUTED != 0 {
            self.fail("a method is missing its parameters");
            return NONE;
        }
        if self.eat(Kind::Colon) {
            let value = self.assignment();
            let mut node = self.node(Shape::Property, start);
            (node.a, node.b) = (key, value);
            node.flags = flags;
            return self.tree.add(node);
        }
        if !is_name {
            self.fail("this property is missing its value");
            return NONE;
        }
        let value = if self.eat(Kind::Assign) {
            self.assignment()
        } else {
            NONE
        };
        let mut node = self.node(Shape::Shorthand, start);
        (node.a, node.b) = (key, value);
        self.tree.add(node)
    }

    /// Whether the current word modifies the key after it, instead of being the key.
    pub(super) fn modifies_key(&mut self) -> bool {
        self.peek(|p| {
            matches!(
                p.kind(),
                Kind::Word
                    | Kind::String
                    | Kind::Number
                    | Kind::OpenBracket
                    | Kind::Private
                    | Kind::Star
            )
        })
    }

    pub(super) fn key(&mut self, flags: &mut u32) -> u32 {
        match self.kind() {
            Kind::Word => self.leaf(Shape::Name),
            Kind::String => self.leaf(Shape::String),
            Kind::Number => self.leaf(Shape::Number),
            Kind::Private => self.leaf(Shape::Private),
            Kind::OpenBracket => {
                self.bump();
                *flags |= flag::COMPUTED;
                let key = self.enclosed(Self::assignment);
                self.expect(Kind::CloseBracket);
                key
            }
            _ => {
                self.fail("a name is missing here");
                NONE
            }
        }
    }

    pub(super) fn template(&mut self, read: impl Fn(&mut Self) -> u32) -> u32 {
        let start = self.start();
        let mut parts = Links::new();
        let mut from = start as usize + 1;
        loop {
            let goes_on = self.lexer.template_text(from);
            if self.failed() {
                return NONE;
            }
            let end = self.lexer.at;
            let text = Node::new(Shape::TemplateText, from as u32, end as u32);
            let text = self.tree.add(text);
            parts.push(self.tree, text);
            if !goes_on {
                self.lexer.at = end + 1;
                self.lexer.token.end = end as u32 + 1;
                break;
            }
            self.lexer.at = end + 2;
            self.lexer.token.end = end as u32 + 2;
            self.bump();
            let value = self.nested(|p| p.enclosed(|p| read(p)));
            parts.push(self.tree, value);
            if !self.is(Kind::CloseBrace) {
                self.expect(Kind::CloseBrace);
                return NONE;
            }
            from = self.start() as usize + 1;
        }
        self.bump();
        let mut node = self.node(Shape::Template, start);
        node.a = parts.first;
        self.tree.add(node)
    }
}
