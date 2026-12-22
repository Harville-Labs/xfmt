use super::{
    super::{
        node::{Kind as Shape, Links, NONE, flag},
        pieces::Kind as Mark,
        token::{Kind, Word},
    },
    Parser,
};

impl Parser<'_, '_> {
    pub(super) fn eat_heritage(&mut self) -> bool {
        let index = self.lexer.pieces.len();
        let found = self.eat_word(Word::Extends);
        if found {
            self.lexer.pieces.change(index, Mark::Heritage);
        }
        found
    }

    pub(super) fn decorators(&mut self) -> u32 {
        let mut items = Links::new();
        while self.is(Kind::At) {
            let start = self.start();
            self.bump();
            let value = self.enclosed(Self::left_hand_side);
            let mut node = self.node(Shape::Decorator, start);
            node.a = value;
            let id = self.tree.add(node);
            items.push(self.tree, id);
        }
        items.first
    }

    pub(super) fn class(&mut self, decorators: u32, flags: u32) -> u32 {
        let start = self.start();
        let mut flags = flags;
        if self.has_types && self.eat_word(Word::Abstract) {
            flags |= flag::ABSTRACT;
        }
        if !self.eat_word(Word::Class) {
            self.fail("a class is missing after these decorators");
            return NONE;
        }
        let is_name = self.is(Kind::Word)
            && !self.is_word(Word::Extends)
            && (!self.is_word(Word::Implements) || self.peek(|p| p.is_word(Word::Implements)));
        let name = if is_name {
            self.leaf(Shape::Name)
        } else {
            NONE
        };
        let types = if self.is(Kind::Less) && self.has_types {
            self.type_parameters()
        } else {
            NONE
        };
        let heritage = self.heritage();
        let body = self.class_body();
        let mut node = self.node(Shape::Class, start);
        (node.a, node.b, node.c, node.d, node.e) = (name, types, heritage, body, decorators);
        node.flags = flags;
        self.tree.add(node)
    }

    fn heritage(&mut self) -> u32 {
        let start = self.start();
        let (mut superclass, mut types, mut implemented) = (NONE, NONE, NONE);
        if self.eat_heritage() {
            let expression = self.enclosed(Self::left_hand_side);
            (superclass, types) = self.split_type_arguments(expression);
            if self.is(Kind::Less) && self.has_types {
                types = self.type_arguments();
            }
        }
        if self.has_types && self.eat_word(Word::Implements) {
            implemented = self.type_list();
        }
        if superclass == NONE && implemented == NONE {
            return NONE;
        }
        let mut node = self.node(Shape::Heritage, start);
        (node.a, node.b, node.c) = (superclass, types, implemented);
        self.tree.add(node)
    }

    pub(super) fn type_list(&mut self) -> u32 {
        let mut items = Links::new();
        loop {
            let item = self.type_();
            items.push(self.tree, item);
            if !self.eat(Kind::Comma) {
                return items.first;
            }
        }
    }

    fn class_body(&mut self) -> u32 {
        let start = self.start();
        self.expect(Kind::OpenBrace);
        let mut members = Links::new();
        while !matches!(self.kind(), Kind::CloseBrace | Kind::End) {
            if self.eat(Kind::Semicolon) {
                continue;
            }
            let member = self.enclosed(|p| p.nested(Self::class_member));
            members.push(self.tree, member);
        }
        self.expect(Kind::CloseBrace);
        let mut node = self.node(Shape::ClassBody, start);
        node.a = members.first;
        self.tree.add(node)
    }

    fn class_member(&mut self) -> u32 {
        let start = self.start();
        let decorators = self.decorators();
        let mut flags = 0;
        while let Some(modifier) = self.member_modifier() {
            if modifier == flag::STATIC && self.peek(|p| p.is(Kind::OpenBrace)) {
                self.bump();
                let body = self.function_body();
                let mut node = self.node(Shape::StaticBlock, start);
                node.a = body;
                return self.tree.add(node);
            }
            if !self.modifies_member() {
                break;
            }
            flags |= modifier;
            self.bump();
        }
        if self.eat(Kind::Star) {
            flags |= flag::GENERATOR;
        }
        if self.is(Kind::OpenBracket) && self.has_types && self.is_index_signature() {
            let id = self.index_signature(start, flags);
            self.semicolon();
            return id;
        }
        let key = self.key(&mut flags);
        if self.has_types && self.eat(Kind::Question) {
            flags |= flag::OPTIONAL;
        } else if self.has_types && self.eat(Kind::Not) {
            flags |= flag::DEFINITE;
        }
        if matches!(self.kind(), Kind::OpenParen | Kind::Less) {
            let id = self.method(start, key, flags, decorators);
            if id != NONE && self.tree.get(id).c == NONE {
                self.semicolon();
            }
            return id;
        }
        let annotation = self.annotation();
        let value = if self.eat(Kind::Assign) {
            self.assignment()
        } else {
            NONE
        };
        self.semicolon();
        let mut node = self.node(Shape::Field, start);
        (node.a, node.b, node.c, node.e) = (key, annotation, value, decorators);
        node.flags = flags;
        self.tree.add(node)
    }

    fn member_modifier(&self) -> Option<u32> {
        let modifier = match self.word() {
            Word::Static => flag::STATIC,
            Word::Async => flag::ASYNC,
            Word::Get => flag::GET,
            Word::Set => flag::SET,
            Word::Accessor => flag::ACCESSOR,
            _ if !self.has_types => return None,
            Word::Declare => flag::DECLARE,
            Word::Public => flag::PUBLIC,
            Word::Private => flag::PRIVATE,
            Word::Protected => flag::PROTECTED,
            Word::Abstract => flag::ABSTRACT,
            Word::Override => flag::OVERRIDE,
            Word::Readonly => flag::READONLY,
            _ => return None,
        };
        Some(modifier)
    }

    fn modifies_member(&mut self) -> bool {
        let may_break = matches!(
            self.word(),
            Word::Static | Word::Get | Word::Set | Word::Public | Word::Private | Word::Protected
        );
        self.peek(|p| {
            let starts_key = matches!(
                p.kind(),
                Kind::Word
                    | Kind::String
                    | Kind::Number
                    | Kind::OpenBracket
                    | Kind::Private
                    | Kind::Star
            );
            starts_key && (may_break || !p.after_newline())
        })
    }

    pub(super) fn is_index_signature(&mut self) -> bool {
        self.peek(|p| {
            let is_name = p.is(Kind::Word);
            p.bump();
            is_name && p.is(Kind::Colon)
        })
    }

    pub(super) fn index_signature(&mut self, start: u32, flags: u32) -> u32 {
        self.bump();
        let name = self.name();
        self.expect(Kind::Colon);
        let key = self.type_();
        self.expect(Kind::CloseBracket);
        let value = self.annotation();
        let mut node = self.node(Shape::IndexSignature, start);
        (node.a, node.b, node.c) = (name, key, value);
        node.flags = flags;
        self.tree.add(node)
    }
}
