use super::{
    super::{
        node::{Kind as Shape, Links, NONE, flag},
        token::{Kind, Word},
    },
    Parser,
};

impl Parser<'_, '_> {
    pub(super) fn type_(&mut self) -> u32 {
        self.nested(|p| {
            let no_conditional = std::mem::replace(&mut p.no_conditional_type, false);
            let id = p.type_inner();
            p.no_conditional_type = no_conditional;
            id
        })
    }

    fn type_without_conditional(&mut self) -> u32 {
        self.nested(|p| {
            let no_conditional = std::mem::replace(&mut p.no_conditional_type, true);
            let id = p.type_inner();
            p.no_conditional_type = no_conditional;
            id
        })
    }

    fn type_inner(&mut self) -> u32 {
        let start = self.start();
        if self.starts_function_type() {
            return self.function_type();
        }
        let check = self.union();
        let goes_on = !self.no_conditional_type
            && self.is_word(Word::Extends)
            && !self.after_newline();
        if !goes_on {
            return check;
        }
        self.bump();
        let extended = self.type_without_conditional();
        self.expect(Kind::Question);
        let consequent = self.type_();
        self.expect(Kind::Colon);
        let alternate = self.type_();
        let mut node = self.node(Shape::ConditionalType, start);
        (node.a, node.b, node.c, node.d) = (check, extended, consequent, alternate);
        self.tree.add(node)
    }

    fn starts_function_type(&mut self) -> bool {
        match self.kind() {
            Kind::Less => true,
            Kind::OpenParen => self.peek(|p| match p.kind() {
                Kind::CloseParen | Kind::Ellipsis => true,
                Kind::Word => {
                    p.bump();
                    p.follows_parameter()
                }
                Kind::OpenBrace | Kind::OpenBracket => {
                    p.binding();
                    p.follows_parameter()
                }
                _ => false,
            }),
            Kind::Word if self.is_word(Word::New) => true,
            Kind::Word if self.is_word(Word::Abstract) => self.peek(|p| p.is_word(Word::New)),
            _ => false,
        }
    }

    fn follows_parameter(&mut self) -> bool {
        match self.kind() {
            Kind::Colon | Kind::Comma | Kind::Question | Kind::Assign => true,
            Kind::CloseParen => {
                self.bump();
                self.is(Kind::Arrow)
            }
            _ => false,
        }
    }

    fn function_type(&mut self) -> u32 {
        let start = self.start();
        let mut flags = 0;
        if self.eat_word(Word::Abstract) {
            flags |= flag::ABSTRACT;
        }
        if self.eat_word(Word::New) {
            flags |= flag::NEW;
        }
        let signature_start = self.start();
        let types = if self.is(Kind::Less) {
            self.type_parameters()
        } else {
            NONE
        };
        let parameters = self.parameters();
        self.expect(Kind::Arrow);
        let returns = self.return_type();
        let mut signature = self.node(Shape::Signature, signature_start);
        (signature.a, signature.b, signature.c) = (types, parameters, returns);
        let signature = self.tree.add(signature);
        let mut node = self.node(Shape::FunctionType, start);
        node.a = signature;
        node.flags = flags;
        self.tree.add(node)
    }

    pub(super) fn return_type(&mut self) -> u32 {
        let start = self.start();
        let asserts = self.is_word(Word::Asserts)
            && self.peek(|p| p.is(Kind::Word) && !p.after_newline() && !p.is_word(Word::Is));
        let is_predicate = asserts
            || self.is(Kind::Word)
                && self.peek(|p| p.is_word(Word::Is) && !p.after_newline());
        if !is_predicate {
            return self.type_();
        }
        if asserts {
            self.bump();
        }
        let name = self.name();
        let annotation = if self.is_word(Word::Is) && !self.after_newline() {
            self.bump();
            self.type_()
        } else {
            NONE
        };
        let mut node = self.node(Shape::Predicate, start);
        (node.a, node.b) = (name, annotation);
        node.flags |= if asserts { flag::ASSERTS } else { 0 };
        self.tree.add(node)
    }

    fn union(&mut self) -> u32 {
        self.type_operators(Kind::BitOr, Shape::Union, |p| {
            p.type_operators(Kind::BitAnd, Shape::Intersection, Self::operator_type)
        })
    }

    fn type_operators(
        &mut self,
        separator: Kind,
        shape: Shape,
        read: impl Fn(&mut Self) -> u32,
    ) -> u32 {
        let start = self.start();
        let is_led = self.eat(separator);
        let first = if is_led && self.starts_function_type() {
            self.function_type()
        } else {
            read(self)
        };
        if !self.is(separator) {
            return first;
        }
        let mut items = Links::new();
        items.push(self.tree, first);
        while self.eat(separator) {
            let item = if self.starts_function_type() {
                self.function_type()
            } else {
                read(self)
            };
            items.push(self.tree, item);
        }
        let mut node = self.node(shape, start);
        node.a = items.first;
        self.tree.add(node)
    }

    fn operator_type(&mut self) -> u32 {
        let word = self.word();
        let is_operator = match word {
            Word::Keyof | Word::Readonly | Word::Unique => self.peek(|p| {
                let starts = matches!(
                    p.kind(),
                    Kind::Word
                        | Kind::OpenBrace
                        | Kind::OpenBracket
                        | Kind::OpenParen
                        | Kind::String
                        | Kind::Template
                );
                starts && !p.after_newline() && !matches!(p.word(), Word::Extends | Word::Is)
            }),
            Word::Infer => self.peek(|p| p.is(Kind::Word) && !p.is_word(Word::Extends)),
            _ => false,
        };
        if !is_operator {
            return self.postfix_type();
        }
        let start = self.start();
        if word == Word::Infer {
            return self.infer();
        }
        let name = self.leaf(Shape::Name);
        let operand = self.nested(Self::operator_type);
        let mut node = self.node(Shape::TypeOperator, start);
        (node.a, node.b) = (operand, name);
        self.tree.add(node)
    }

    fn infer(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let name = self.name();
        let mut constraint = NONE;
        if self.is_word(Word::Extends) {
            let is_inside = self.no_conditional_type;
            let found = self.guess(|p| {
                p.bump();
                let id = p.type_without_conditional();
                (is_inside || !p.is(Kind::Question)).then_some(id)
            });
            constraint = found.unwrap_or(NONE);
        }
        let mut node = self.node(Shape::Infer, start);
        (node.a, node.b) = (name, constraint);
        self.tree.add(node)
    }

    fn postfix_type(&mut self) -> u32 {
        let start = self.start();
        let mut left = self.primary_type();
        while self.is(Kind::OpenBracket) && !self.after_newline() {
            self.bump();
            let index = if self.is(Kind::CloseBracket) {
                NONE
            } else {
                self.type_()
            };
            self.expect(Kind::CloseBracket);
            let shape = if index == NONE {
                Shape::ArrayType
            } else {
                Shape::IndexedType
            };
            let mut node = self.node(shape, start);
            (node.a, node.b) = (left, index);
            left = self.tree.add(node);
        }
        left
    }

    fn primary_type(&mut self) -> u32 {
        let start = self.start();
        match self.kind() {
            Kind::OpenBrace => {
                if self.is_mapped_type() {
                    self.mapped_type()
                } else {
                    self.object_type(Shape::ObjectType)
                }
            }
            Kind::OpenBracket => self.tuple(),
            Kind::OpenParen => {
                self.bump();
                let id = self.type_();
                self.expect(Kind::CloseParen);
                self.flag(id, flag::PARENTHESIZED);
                id
            }
            Kind::String => self.leaf(Shape::String),
            Kind::Number => self.leaf(Shape::Number),
            Kind::Template => self.template(Self::type_),
            Kind::Minus => {
                self.bump();
                let operand = self.leaf(Shape::Number);
                let mut node = self.node(Shape::Unary, start);
                node.op = Kind::Minus;
                node.a = operand;
                self.tree.add(node)
            }
            Kind::Word if self.is_word(Word::Import) => self.import_type(false),
            Kind::Word if self.is_word(Word::Typeof) => self.type_query(),
            Kind::Word => self.type_name(),
            _ => {
                self.fail("a type is missing here");
                NONE
            }
        }
    }

    pub(super) fn qualified(&mut self) -> u32 {
        let start = self.start();
        let mut left = self.name();
        while self.eat(Kind::Dot) {
            let right = if self.is(Kind::Private) {
                self.leaf(Shape::Private)
            } else {
                self.name()
            };
            let mut node = self.node(Shape::Qualified, start);
            (node.a, node.b) = (left, right);
            left = self.tree.add(node);
        }
        left
    }

    fn type_name(&mut self) -> u32 {
        let start = self.start();
        let name = self.qualified();
        let types = self.optional_type_arguments();
        let mut node = self.node(Shape::TypeName, start);
        (node.a, node.b) = (name, types);
        self.tree.add(node)
    }

    fn optional_type_arguments(&mut self) -> u32 {
        if matches!(self.kind(), Kind::Less | Kind::ShiftLeft) && !self.after_newline() {
            self.type_arguments()
        } else {
            NONE
        }
    }

    fn type_query(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        if self.is_word(Word::Import) {
            let id = self.import_type(true);
            if id != NONE {
                self.tree.node(id).start = start;
            }
            return id;
        }
        let name = self.qualified();
        let types = self.optional_type_arguments();
        let mut node = self.node(Shape::TypeQuery, start);
        (node.a, node.b) = (name, types);
        self.tree.add(node)
    }

    fn import_type(&mut self, is_query: bool) -> u32 {
        let start = self.start();
        self.bump();
        self.expect(Kind::OpenParen);
        let argument = self.type_();
        let attributes = if self.eat(Kind::Comma) && !self.is(Kind::CloseParen) {
            let id = self.object();
            self.eat(Kind::Comma);
            id
        } else {
            NONE
        };
        self.expect(Kind::CloseParen);
        let qualifier = if self.eat(Kind::Dot) {
            self.qualified()
        } else {
            NONE
        };
        let types = self.optional_type_arguments();
        let mut node = self.node(Shape::ImportType, start);
        (node.a, node.b, node.c, node.d) = (argument, attributes, qualifier, types);
        node.flags |= if is_query { flag::TYPE } else { 0 };
        self.tree.add(node)
    }

    fn tuple(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let mut items = Links::new();
        while !matches!(self.kind(), Kind::CloseBracket | Kind::End) {
            let item = self.tuple_item();
            items.push(self.tree, item);
            if !self.eat(Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::CloseBracket);
        let mut node = self.node(Shape::Tuple, start);
        node.a = items.first;
        self.tree.add(node)
    }

    fn tuple_item(&mut self) -> u32 {
        let start = self.start();
        let is_rest = self.eat(Kind::Ellipsis);
        let is_named = self.is(Kind::Word)
            && self.peek(|p| p.is(Kind::Colon) || p.eat(Kind::Question) && p.is(Kind::Colon));
        if is_named {
            let name = self.name();
            let is_optional = self.eat(Kind::Question);
            let annotation = self.annotation();
            let mut node = self.node(Shape::TupleMember, start);
            (node.a, node.b) = (name, annotation);
            node.flags |= if is_optional { flag::OPTIONAL } else { 0 };
            node.flags |= if is_rest { flag::REST } else { 0 };
            return self.tree.add(node);
        }
        let value = self.type_();
        let shape = match () {
            () if is_rest => Shape::RestType,
            () if self.eat(Kind::Question) => Shape::OptionalType,
            () => return value,
        };
        let mut node = self.node(shape, start);
        node.a = value;
        self.tree.add(node)
    }

    fn is_mapped_type(&mut self) -> bool {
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

    fn mapped_type(&mut self) -> u32 {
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

    pub(super) fn type_parameters(&mut self) -> u32 {
        let start = self.start();
        self.expect(Kind::Less);
        let mut items = Links::new();
        while !matches!(self.kind(), Kind::Greater | Kind::End) {
            let item = self.type_parameter();
            items.push(self.tree, item);
            if !self.eat(Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::Greater);
        let mut node = self.node(Shape::TypeParameters, start);
        node.a = items.first;
        self.tree.add(node)
    }

    fn type_parameter(&mut self) -> u32 {
        let start = self.start();
        let mut flags = 0;
        while let modifier @ (Word::Const | Word::In | Word::Out) = self.word() {
            if !self.peek(|p| p.is(Kind::Word) && !p.is_word(Word::Extends)) {
                break;
            }
            flags |= match modifier {
                Word::Const => flag::CONST,
                Word::In => flag::IN,
                _ => flag::OUT,
            };
            self.bump();
        }
        let name = self.name();
        let constraint = if self.eat_word(Word::Extends) {
            self.type_()
        } else {
            NONE
        };
        let default = if self.eat(Kind::Assign) {
            self.type_()
        } else {
            NONE
        };
        let mut node = self.node(Shape::TypeParameter, start);
        (node.a, node.b, node.c) = (name, constraint, default);
        node.flags = flags;
        self.tree.add(node)
    }

    pub(super) fn type_arguments(&mut self) -> u32 {
        let start = self.start();
        if self.is(Kind::ShiftLeft) {
            self.lexer.reread_less();
        }
        self.expect(Kind::Less);
        let mut items = Links::new();
        while !matches!(self.kind(), Kind::Greater | Kind::End) {
            let item = self.type_();
            items.push(self.tree, item);
            if !self.eat(Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::Greater);
        let mut node = self.node(Shape::TypeArguments, start);
        node.a = items.first;
        self.tree.add(node)
    }
}
