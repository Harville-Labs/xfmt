use super::{
    super::{
        node::{Kind as Shape, Links, NONE, Node, flag},
        token::{Kind, Word},
    },
    Parser,
};

impl Parser<'_, '_> {
    pub(super) fn import(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let mut node = Node::new(Shape::Import, start, start);
        if self.has_types && self.is_word(Word::Type) && self.peek(Self::continues_type_import) {
            self.bump();
            node.flags |= flag::TYPE;
        }
        if !self.is(Kind::String) {
            if self.is(Kind::Word) {
                node.a = self.name();
                if self.is(Kind::Assign) {
                    return self.import_equals(start, node.a, node.flags);
                }
                if !self.is_word(Word::From) {
                    self.expect(Kind::Comma);
                }
            }
            node.b = match self.kind() {
                Kind::Star => self.namespace(),
                Kind::OpenBrace => self.specifiers(),
                _ => NONE,
            };
            if !self.eat_word(Word::From) {
                self.fail("expected `from` here");
            }
        }
        node.c = self.source();
        node.d = self.attributes(&mut node.flags);
        self.semicolon();
        node.end = self.lexer.previous_end;
        self.tree.add(node)
    }

    fn continues_type_import(&mut self) -> bool {
        match self.kind() {
            Kind::OpenBrace | Kind::Star => true,
            Kind::Word if self.is_word(Word::From) => {
                self.bump();
                self.is_word(Word::From) || self.is(Kind::Assign)
            }
            kind => kind == Kind::Word,
        }
    }

    fn import_equals(&mut self, start: u32, name: u32, flags: u32) -> u32 {
        self.bump();
        let target = self.left_hand_side();
        self.semicolon();
        let mut node = self.node(Shape::ImportEquals, start);
        (node.a, node.b) = (name, target);
        node.flags = flags;
        self.tree.add(node)
    }

    fn namespace(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let name = if self.eat_word(Word::As) {
            self.module_name()
        } else {
            NONE
        };
        let mut node = self.node(Shape::Namespace, start);
        node.a = name;
        self.tree.add(node)
    }

    fn module_name(&mut self) -> u32 {
        if self.is(Kind::String) {
            self.leaf(Shape::String)
        } else {
            self.name()
        }
    }

    fn source(&mut self) -> u32 {
        if !self.is(Kind::String) {
            self.fail("the name of a module is missing here");
            return NONE;
        }
        self.leaf(Shape::String)
    }

    fn attributes(&mut self, flags: &mut u32) -> u32 {
        let is_assert = self.is_word(Word::Other)
            && self.is(Kind::Word)
            && !self.after_newline()
            && self.text(self.start()) == b"assert";
        if !is_assert && !self.is_word(Word::With) {
            return NONE;
        }
        self.bump();
        *flags |= if is_assert { flag::ASSERTS } else { 0 };
        if self.is(Kind::OpenBrace) {
            self.object()
        } else {
            self.expect(Kind::OpenBrace);
            NONE
        }
    }

    fn text(&self, start: u32) -> &[u8] {
        &self.lexer.source[start as usize..self.lexer.token.end as usize]
    }

    fn specifiers(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let opened = self.opened();
        let mut items = Links::new();
        while !matches!(self.kind(), Kind::CloseBrace | Kind::End) {
            let item = self.specifier();
            items.push(self.tree, item);
            if !self.eat(Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::CloseBrace);
        let mut node = self.node(Shape::Specifiers, start);
        node.a = items.first;
        node.flags |= opened;
        self.tree.add(node)
    }

    fn specifier(&mut self) -> u32 {
        let start = self.start();
        let is_type = self.has_types && self.is_word(Word::Type) && self.peek(Self::follows_type);
        if is_type {
            self.bump();
        }
        let name = self.module_name();
        let alias = if self.eat_word(Word::As) {
            self.module_name()
        } else {
            NONE
        };
        let mut node = self.node(Shape::Specifier, start);
        (node.a, node.b) = (name, alias);
        node.flags |= if is_type { flag::TYPE } else { 0 };
        self.tree.add(node)
    }

    fn follows_type(&mut self) -> bool {
        if !self.is_word(Word::As) {
            return matches!(self.kind(), Kind::Word | Kind::String);
        }
        self.bump();
        if self.is_word(Word::As) {
            self.bump();
            return self.is(Kind::Word);
        }
        !matches!(self.kind(), Kind::Word | Kind::String)
    }

    pub(super) fn export(&mut self, decorators: u32) -> u32 {
        let start = self.start();
        self.bump();
        let shape = match self.kind() {
            Kind::Assign => {
                self.bump();
                let value = self.expression();
                self.semicolon();
                let mut node = self.node(Shape::ExportAssignment, start);
                node.a = value;
                return self.tree.add(node);
            }
            Kind::Star | Kind::OpenBrace => return self.export_from(start, 0),
            _ => match self.word() {
                Word::Default => Shape::ExportDefault,
                Word::Type
                    if self.has_types
                        && self.peek(|p| matches!(p.kind(), Kind::Star | Kind::OpenBrace)) =>
                {
                    self.bump();
                    return self.export_from(start, flag::TYPE);
                }
                Word::As if self.has_types => {
                    self.bump();
                    self.bump();
                    let name = self.name();
                    self.semicolon();
                    let mut node = self.node(Shape::ExportNamespace, start);
                    node.a = name;
                    return self.tree.add(node);
                }
                _ => Shape::Export,
            },
        };
        let value = if shape == Shape::ExportDefault {
            self.bump();
            self.default_value()
        } else {
            self.statement()
        };
        if value == NONE {
            return NONE;
        }
        let is_exportable = !matches!(
            self.tree.get(value).kind,
            Shape::ExpressionStatement | Shape::Block | Shape::Empty | Shape::Export
        );
        if shape == Shape::Export && !is_exportable {
            self.fail("this statement cannot be exported");
            return NONE;
        }
        let mut node = self.node(shape, start);
        (node.a, node.e) = (value, decorators);
        self.tree.add(node)
    }

    fn default_value(&mut self) -> u32 {
        let start = self.start();
        let is_declaration = match self.word() {
            Word::Function => true,
            Word::Async => self.peek(|p| p.is_word(Word::Function) && !p.after_newline()),
            Word::Interface => self.has_types && self.peek(|p| p.is(Kind::Word)),
            Word::Abstract => self.has_types && self.peek(|p| p.is_word(Word::Class)),
            Word::Class => true,
            _ => self.is(Kind::At),
        };
        if is_declaration {
            return self.statement();
        }
        let value = self.assignment();
        self.semicolon();
        let mut node = self.node(Shape::ExpressionStatement, start);
        node.a = value;
        self.tree.add(node)
    }

    fn export_from(&mut self, start: u32, flags: u32) -> u32 {
        let mut flags = flags;
        let is_all = self.is(Kind::Star);
        let names = if is_all {
            self.namespace()
        } else {
            self.specifiers()
        };
        let (mut source, mut attributes) = (NONE, NONE);
        if is_all || self.is_word(Word::From) {
            if !self.eat_word(Word::From) {
                self.fail("expected `from` here");
            }
            source = self.source();
            attributes = self.attributes(&mut flags);
        }
        self.semicolon();
        let mut node = self.node(Shape::ExportFrom, start);
        (node.a, node.b, node.c) = (names, source, attributes);
        node.flags = flags;
        self.tree.add(node)
    }

    pub(super) fn type_alias(&mut self, start: u32) -> u32 {
        self.bump();
        let name = self.name();
        let types = if self.is(Kind::Less) {
            self.type_parameters()
        } else {
            NONE
        };
        self.expect(Kind::Assign);
        let value = self.type_();
        self.semicolon();
        let mut node = self.node(Shape::TypeAlias, start);
        (node.a, node.b, node.c) = (name, types, value);
        self.tree.add(node)
    }

    pub(super) fn interface(&mut self, start: u32) -> u32 {
        self.bump();
        let name = self.name();
        let types = if self.is(Kind::Less) {
            self.type_parameters()
        } else {
            NONE
        };
        let extended = if self.eat_word(Word::Extends) {
            self.type_list()
        } else {
            NONE
        };
        let members = self.object_type(Shape::ObjectType);
        let mut node = self.node(Shape::Interface, start);
        (node.a, node.b, node.c, node.d) = (name, types, extended, members);
        self.tree.add(node)
    }

    pub(super) fn enumeration(&mut self, start: u32, flags: u32) -> u32 {
        self.bump();
        let name = self.name();
        self.expect(Kind::OpenBrace);
        let mut members = Links::new();
        while !matches!(self.kind(), Kind::CloseBrace | Kind::End) {
            let member_start = self.start();
            let mut member_flags = 0;
            let key = self.key(&mut member_flags);
            let value = if self.eat(Kind::Assign) {
                self.enclosed(Self::assignment)
            } else {
                NONE
            };
            let mut node = self.node(Shape::EnumMember, member_start);
            (node.a, node.b) = (key, value);
            node.flags = member_flags;
            let member = self.tree.add(node);
            members.push(self.tree, member);
            if !self.eat(Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::CloseBrace);
        let mut node = self.node(Shape::Enum, start);
        (node.a, node.b) = (name, members.first);
        node.flags = flags;
        self.tree.add(node)
    }

    pub(super) fn module(&mut self, start: u32) -> u32 {
        let keyword = self.leaf(Shape::Name);
        let name = match self.kind() {
            Kind::OpenBrace => NONE,
            Kind::String => self.leaf(Shape::String),
            _ => self.qualified(),
        };
        let body = if self.is(Kind::OpenBrace) {
            self.block()
        } else {
            self.semicolon();
            NONE
        };
        let mut node = self.node(Shape::Module, start);
        (node.a, node.b, node.c) = (name, body, keyword);
        self.tree.add(node)
    }
}
