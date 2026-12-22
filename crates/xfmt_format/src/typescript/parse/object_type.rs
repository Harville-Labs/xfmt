use super::{
    super::{
        node::{Kind as Shape, Links, NONE, flag},
        pieces::Kind as Mark,
        token::{Kind, Word},
    },
    Parser,
};

impl Parser<'_, '_> {
    pub(super) fn is_mapped_type(&mut self) -> bool {
        self.peek(|p| {
            if matches!(p.kind(), Kind::Plus | Kind::Minus) {
                return true;
            }
            p.eat_word(Word::Readonly);
            let is_open = p.eat(Kind::OpenBracket);
            p.bump();
            is_open && p.is_word(Word::In)
        })
    }

    pub(super) fn mapped_type(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let mut flags = self.opened();
        if matches!(self.kind(), Kind::Plus | Kind::Minus) {
            let is_minus = self.is(Kind::Minus);
            flags |= if is_minus {
                flag::MINUS_READONLY
            } else {
                flag::PLUS
            };
            self.bump();
        }
        if self.eat_word(Word::Readonly) && flags & flag::MINUS_READONLY == 0 {
            flags |= flag::READONLY;
        }
        self.expect(Kind::OpenBracket);
        let name = self.name();
        self.bump();
        let constraint = self.type_();
        let renamed = if self.eat_word(Word::As) {
            self.type_()
        } else {
            NONE
        };
        self.expect(Kind::CloseBracket);
        match self.kind() {
            Kind::Minus => {
                self.bump();
                flags |= flag::MINUS_OPTIONAL;
            }
            Kind::Plus => {
                self.bump();
                flags |= flag::DEFINITE | flag::OPTIONAL;
            }
            Kind::Question => flags |= flag::OPTIONAL,
            _ => {}
        }
        if flags & (flag::OPTIONAL | flag::MINUS_OPTIONAL) != 0 {
            self.expect(Kind::Question);
        }
        let value = self.annotation();
        if !self.eat(Kind::Semicolon) {
            self.eat(Kind::Comma);
        }
        self.optional(Mark::Separator, b";,");
        self.expect(Kind::CloseBrace);
        let mut node = self.node(Shape::MappedType, start);
        (node.a, node.b, node.c, node.d) = (name, constraint, renamed, value);
        node.flags = flags;
        self.tree.add(node)
    }

    pub(super) fn object_type(&mut self, shape: Shape) -> u32 {
        let start = self.start();
        self.expect(Kind::OpenBrace);
        let opened = self.opened();
        let mut members = Links::new();
        while !matches!(self.kind(), Kind::CloseBrace | Kind::End) {
            let member = self.enclosed(|p| p.nested(Self::type_member));
            members.push(self.tree, member);
            let is_separated = matches!(self.kind(), Kind::Semicolon | Kind::Comma);
            if is_separated {
                self.bump();
            } else if !self.after_newline() && !self.is(Kind::CloseBrace) {
                self.fail("a separator is missing between these members");
            }
            self.optional(Mark::Separator, b";,");
        }
        self.expect(Kind::CloseBrace);
        let mut node = self.node(shape, start);
        node.a = members.first;
        node.flags |= opened;
        self.tree.add(node)
    }

    fn type_member(&mut self) -> u32 {
        let start = self.start();
        let is_construct = self.is_word(Word::New)
            && self.peek(|p| matches!(p.kind(), Kind::OpenParen | Kind::Less));
        if is_construct || matches!(self.kind(), Kind::OpenParen | Kind::Less) {
            if is_construct {
                self.bump();
            }
            let signature = self.signature();
            let mut node = self.node(Shape::CallSignature, start);
            node.a = signature;
            node.flags |= if is_construct { flag::NEW } else { 0 };
            return self.tree.add(node);
        }
        let mut flags = 0;
        while let modifier @ (Word::Readonly | Word::Get | Word::Set) = self.word() {
            if !self.modifies_key() {
                break;
            }
            flags |= match modifier {
                Word::Readonly => flag::READONLY,
                Word::Get => flag::GET,
                _ => flag::SET,
            };
            self.bump();
        }
        if self.is(Kind::OpenBracket) && self.is_index_signature() {
            return self.index_signature(start, flags);
        }
        let key = self.key(&mut flags);
        if self.eat(Kind::Question) {
            flags |= flag::OPTIONAL;
        }
        let mut node = if matches!(self.kind(), Kind::OpenParen | Kind::Less) {
            let signature = self.signature();
            let mut node = self.node(Shape::MethodSignature, start);
            node.b = signature;
            node
        } else {
            let annotation = self.annotation();
            let mut node = self.node(Shape::PropertySignature, start);
            node.b = annotation;
            node
        };
        node.a = key;
        node.flags = flags;
        self.tree.add(node)
    }
}
