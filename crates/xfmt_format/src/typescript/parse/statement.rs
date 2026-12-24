use super::{
    super::{
        node::{Kind as Shape, Links, NONE, flag},
        pieces::Kind as Mark,
        token::{Kind, Word},
    },
    Parser,
};

impl Parser<'_, '_> {
    /// Reads statements up to a `}` or the end of the file.
    pub(super) fn statements(&mut self, allows_directives: bool) -> u32 {
        let mut items = Links::new();
        let mut allows_directives = allows_directives;
        while !matches!(self.kind(), Kind::CloseBrace | Kind::End) {
            if self.eat(Kind::Semicolon) {
                continue;
            }
            allows_directives &= self.is(Kind::String);
            let id = self.statement();
            if allows_directives && id != NONE {
                let node = *self.tree.get(id);
                let is_directive = self.tree.is(node.a, Shape::String)
                    && !self.tree.get(node.a).has(flag::PARENTHESIZED);
                if is_directive {
                    self.tree.node(id).kind = Shape::Directive;
                } else {
                    allows_directives = false;
                }
            }
            items.push(self.tree, id);
        }
        items.first
    }

    pub(super) fn semicolon(&mut self) {
        let ends = matches!(self.kind(), Kind::CloseBrace | Kind::End) || self.after_newline();
        if self.eat(Kind::Semicolon) {
            return;
        }
        if !ends {
            self.fail("a semicolon or a line break is missing here");
        }
        self.optional(Mark::Semicolon, b"");
    }

    pub(super) fn statement(&mut self) -> u32 {
        self.nested(Self::statement_inner)
    }

    fn statement_inner(&mut self) -> u32 {
        let start = self.start();
        match self.kind() {
            Kind::OpenBrace => return self.block(),
            Kind::Semicolon => {
                self.bump();
                let node = self.node(Shape::Empty, start);
                return self.tree.add(node);
            }
            Kind::At => {
                let decorators = self.decorators();
                if self.is_word(Word::Export) {
                    return self.export(decorators);
                }
                return self.class_declaration(start, decorators);
            }
            Kind::Word => {}
            _ => return self.expression_statement(),
        }
        match self.word() {
            Word::If => self.if_statement(),
            Word::For => self.for_statement(),
            Word::While => {
                self.bump();
                let test = self.condition();
                let body = self.statement();
                self.finish(Shape::While, start, [test, body, NONE])
            }
            Word::Do => {
                self.bump();
                let body = self.statement();
                if !self.eat_word(Word::While) {
                    self.fail("expected `while` after this body");
                }
                let test = self.condition();
                self.eat(Kind::Semicolon);
                self.finish(Shape::DoWhile, start, [body, test, NONE])
            }
            Word::With => {
                self.bump();
                let object = self.condition();
                let body = self.statement();
                self.finish(Shape::With, start, [object, body, NONE])
            }
            Word::Return => self.jump(Shape::Return, Self::expression),
            Word::Throw => self.jump(Shape::Throw, Self::expression),
            Word::Break => self.jump(Shape::Break, Self::name),
            Word::Continue => self.jump(Shape::Continue, Self::name),
            Word::Debugger => {
                self.bump();
                self.semicolon();
                self.finish(Shape::Debugger, start, [NONE; 3])
            }
            Word::Switch => self.switch(),
            Word::Try => self.try_statement(),
            Word::Function => self.function(flag::STATEMENT),
            Word::Class => self.class_declaration(start, NONE),
            Word::Var => self.variables_statement(start),
            Word::Const if self.has_types && self.peek(|p| p.is_word(Word::Enum)) => {
                self.bump();
                self.enumeration(start, flag::CONST)
            }
            Word::Const => self.variables_statement(start),
            Word::Import if !self.peek(|p| matches!(p.kind(), Kind::OpenParen | Kind::Dot)) => {
                self.import()
            }
            Word::Export => self.export(NONE),
            Word::Enum if self.has_types => self.enumeration(start, 0),
            Word::Other => self.expression_statement(),
            _ => self.contextual_statement(start),
        }
    }

    fn finish(&mut self, shape: Shape, start: u32, fields: [u32; 3]) -> u32 {
        let mut node = self.node(shape, start);
        [node.a, node.b, node.c] = fields;
        self.tree.add(node)
    }

    fn contextual_statement(&mut self, start: u32) -> u32 {
        let starts_name = |p: &mut Self| p.is(Kind::Word) && !p.after_newline();
        match self.word() {
            Word::Let
                if self.peek(|p| {
                    matches!(p.kind(), Kind::Word | Kind::OpenBrace | Kind::OpenBracket)
                        && !matches!(p.word(), Word::In | Word::Instanceof | Word::Of)
                }) =>
            {
                self.variables_statement(start)
            }
            Word::Using if self.peek(|p| starts_name(p) && !p.word().is_reserved()) => {
                self.variables_statement(start)
            }
            Word::Await if self.starts_await_using() => self.variables_statement(start),
            Word::Async if self.peek(|p| p.is_word(Word::Function) && !p.after_newline()) => {
                self.bump();
                let id = self.function(flag::STATEMENT | flag::ASYNC);
                if id != NONE {
                    self.tree.node(id).start = start;
                }
                id
            }
            _ if self.has_types => self.typed_statement(start),
            _ => self.expression_statement(),
        }
    }

    fn starts_await_using(&mut self) -> bool {
        self.peek(|p| {
            let is_using = p.eat_word(Word::Using);
            is_using && p.is(Kind::Word) && !p.after_newline() && !p.word().is_reserved()
        })
    }

    fn typed_statement(&mut self, start: u32) -> u32 {
        let starts_name = |p: &mut Self| p.is(Kind::Word) && !p.after_newline();
        match self.word() {
            Word::Type if self.peek(starts_name) => self.type_alias(start),
            Word::Interface if self.peek(starts_name) => self.interface(start),
            Word::Abstract if self.peek(|p| p.is_word(Word::Class) && !p.after_newline()) => {
                self.class_declaration(start, NONE)
            }
            Word::Namespace | Word::Module
                if self.peek(|p| {
                    matches!(p.kind(), Kind::Word | Kind::String) && !p.after_newline()
                }) =>
            {
                self.module(start)
            }
            Word::Global if self.peek(|p| p.is(Kind::OpenBrace)) => self.module(start),
            Word::Declare if self.peek(starts_name) => {
                self.bump();
                let id = self.statement();
                if id != NONE {
                    self.flag(id, flag::DECLARE);
                    self.tree.node(id).start = start;
                }
                id
            }
            _ => self.expression_statement(),
        }
    }

    pub(super) fn class_declaration(&mut self, start: u32, decorators: u32) -> u32 {
        let id = self.class(decorators, flag::STATEMENT);
        if id != NONE {
            self.tree.node(id).start = start;
        }
        id
    }

    fn expression_statement(&mut self) -> u32 {
        let start = self.start();
        let is_word = self.is(Kind::Word);
        let value = self.expression();
        if is_word && self.is(Kind::Colon) && self.tree.is(value, Shape::Name) {
            self.bump();
            let body = self.statement();
            return self.finish(Shape::Labeled, start, [value, body, NONE]);
        }
        self.semicolon();
        self.finish(Shape::ExpressionStatement, start, [value, NONE, NONE])
    }

    pub(super) fn block(&mut self) -> u32 {
        let start = self.start();
        self.expect(Kind::OpenBrace);
        let first = self.statements(false);
        self.expect(Kind::CloseBrace);
        self.finish(Shape::Block, start, [first, NONE, NONE])
    }

    fn condition(&mut self) -> u32 {
        self.expect(Kind::OpenParen);
        let test = self.enclosed(Self::expression);
        self.expect(Kind::CloseParen);
        test
    }

    /// Reads a chain of `else if` in a loop, so a long one needs no deep stack.
    fn if_statement(&mut self) -> u32 {
        let mut tests = Vec::new();
        let mut alternate = NONE;
        loop {
            let start = self.start();
            self.bump();
            let test = self.condition();
            let consequent = self.statement();
            tests.push((start, test, consequent));
            if !self.eat_word(Word::Else) {
                break;
            }
            if !self.is_word(Word::If) {
                alternate = self.statement();
                break;
            }
        }
        for (start, test, consequent) in tests.into_iter().rev() {
            alternate = self.finish(Shape::If, start, [test, consequent, alternate]);
        }
        alternate
    }

    fn for_statement(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let mut flags = 0;
        if self.eat_word(Word::Await) {
            flags |= flag::ASYNC;
        }
        self.expect(Kind::OpenParen);
        let first = if self.is(Kind::Semicolon) {
            NONE
        } else {
            let no_in = std::mem::replace(&mut self.no_in, true);
            let first = self.for_initializer();
            self.no_in = no_in;
            first
        };
        let shape = match self.word() {
            Word::Of => Shape::ForOf,
            Word::In => Shape::ForIn,
            _ => Shape::For,
        };
        if shape != Shape::For {
            self.bump();
            let object = if shape == Shape::ForOf {
                self.enclosed(Self::assignment)
            } else {
                self.enclosed(Self::expression)
            };
            self.expect(Kind::CloseParen);
            let body = self.statement();
            let id = self.finish(shape, start, [first, object, body]);
            self.flag(id, flags);
            return id;
        }
        self.expect(Kind::Semicolon);
        let test = self.optional_expression(Kind::Semicolon);
        self.expect(Kind::Semicolon);
        let update = self.optional_expression(Kind::CloseParen);
        self.expect(Kind::CloseParen);
        let body = self.statement();
        let mut node = self.node(Shape::For, start);
        (node.a, node.b, node.c, node.d) = (first, test, update, body);
        self.tree.add(node)
    }

    fn optional_expression(&mut self, end: Kind) -> u32 {
        if self.is(end) {
            NONE
        } else {
            self.enclosed(Self::expression)
        }
    }

    fn for_initializer(&mut self) -> u32 {
        let is_declaration = match self.word() {
            Word::Var | Word::Const => true,
            Word::Let => self.peek(|p| {
                matches!(p.kind(), Kind::Word | Kind::OpenBrace | Kind::OpenBracket)
                    && !matches!(p.word(), Word::In | Word::Of)
            }),
            Word::Using => {
                self.peek(|p| p.is(Kind::Word) && !matches!(p.word(), Word::In | Word::Of))
            }
            Word::Await => self.starts_await_using(),
            _ => false,
        };
        if is_declaration {
            self.variables()
        } else {
            self.expression()
        }
    }

    fn variables_statement(&mut self, start: u32) -> u32 {
        let id = self.variables();
        self.semicolon();
        let end = self.lexer.previous_end;
        if id != NONE {
            let node = self.tree.node(id);
            (node.start, node.end) = (start, end);
            node.flags |= flag::STATEMENT;
        }
        id
    }

    pub(super) fn variables(&mut self) -> u32 {
        let start = self.start();
        let mut flags = 0;
        if self.eat_word(Word::Await) {
            flags |= flag::ASYNC;
        }
        let keyword = self.leaf(Shape::Name);
        let mut items = Links::new();
        loop {
            let item = self.declarator();
            items.push(self.tree, item);
            if !self.eat(Kind::Comma) {
                break;
            }
        }
        let mut node = self.node(Shape::Variables, start);
        (node.a, node.b) = (items.first, keyword);
        node.flags = flags;
        self.tree.add(node)
    }

    pub(super) fn declarator(&mut self) -> u32 {
        let start = self.start();
        let binding = self.binding();
        let is_definite = self.has_types && self.eat(Kind::Not);
        let annotation = self.annotation();
        let value = if self.eat(Kind::Assign) {
            self.assignment()
        } else {
            NONE
        };
        let id = self.finish(Shape::Declarator, start, [binding, annotation, value]);
        if is_definite {
            self.flag(id, flag::DEFINITE);
        }
        id
    }

    fn jump(&mut self, shape: Shape, read: impl FnOnce(&mut Self) -> u32) -> u32 {
        let start = self.start();
        self.bump();
        let ends = matches!(self.kind(), Kind::Semicolon | Kind::CloseBrace | Kind::End)
            || self.after_newline();
        let value = if ends { NONE } else { read(self) };
        self.semicolon();
        self.finish(shape, start, [value, NONE, NONE])
    }

    fn switch(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let subject = self.condition();
        self.expect(Kind::OpenBrace);
        let mut cases = Links::new();
        while !matches!(self.kind(), Kind::CloseBrace | Kind::End) {
            let case_start = self.start();
            let test = if self.eat_word(Word::Case) {
                self.enclosed(Self::expression)
            } else {
                if !self.eat_word(Word::Default) {
                    self.fail("expected `case` or `default` here");
                }
                NONE
            };
            self.expect(Kind::Colon);
            let colon = self.lexer.previous_end;
            let mut items = Links::new();
            while !matches!(self.kind(), Kind::CloseBrace | Kind::End)
                && !matches!(self.word(), Word::Case | Word::Default)
            {
                if self.eat(Kind::Semicolon) {
                    continue;
                }
                let item = self.statement();
                items.push(self.tree, item);
            }
            let mut node = self.node(Shape::Case, case_start);
            (node.a, node.b) = (test, items.first);
            node.end = colon;
            let case = self.tree.add(node);
            cases.push(self.tree, case);
        }
        self.expect(Kind::CloseBrace);
        self.finish(Shape::Switch, start, [subject, cases.first, NONE])
    }

    fn try_statement(&mut self) -> u32 {
        let start = self.start();
        self.bump();
        let block = self.block();
        let handler_start = self.start();
        let handler = if self.eat_word(Word::Catch) {
            let (binding, annotation) = if self.eat(Kind::OpenParen) {
                let binding = self.binding();
                let annotation = self.annotation();
                self.expect(Kind::CloseParen);
                (binding, annotation)
            } else {
                (NONE, NONE)
            };
            let body = self.block();
            self.finish(Shape::Catch, handler_start, [binding, annotation, body])
        } else {
            NONE
        };
        let finalizer = if self.eat_word(Word::Finally) {
            self.block()
        } else {
            NONE
        };
        if handler == NONE && finalizer == NONE {
            self.fail("this `try` has no `catch` or `finally`");
        }
        self.finish(Shape::Try, start, [block, handler, finalizer])
    }
}
