use super::{
    super::{
        node::{Kind as Shape, Links, NONE, Node, flag},
        pieces::Kind as Mark,
        token::{Kind, Word},
    },
    Cover, Parser,
};

impl Parser<'_, '_> {
    /// Reads `( ... )`, which is an expression or the parameters of an arrow function.
    pub(super) fn parentheses(&mut self) -> u32 {
        let start = self.start();
        let first_cover = self.covers.len();
        self.bump();
        let mut must_be_arrow = self.is(Kind::CloseParen);
        while !self.is(Kind::CloseParen) {
            let is_rest = self.eat(Kind::Ellipsis);
            let value = if is_rest {
                self.binding()
            } else {
                self.enclosed(Self::assignment)
            };
            let is_optional = self.has_types && self.eat(Kind::Question);
            let annotation = self.annotation();
            must_be_arrow |= is_rest || is_optional || annotation != NONE;
            let value = if annotation != NONE && self.is(Kind::Assign) {
                self.bump();
                let default = self.enclosed(Self::assignment);
                self.joined_default(value, default)
            } else {
                value
            };
            self.covers.push(Cover {
                value,
                annotation,
                is_optional,
                is_rest,
            });
            if !self.eat(Kind::Comma) {
                break;
            }
            must_be_arrow |= self.is(Kind::CloseParen);
        }
        let has_comma = must_be_arrow && self.lexer.pieces.ends_with(self.lexer.source, b",");
        if has_comma {
            self.optional(Mark::Comma, b",");
        }
        let comma = self.lexer.pieces.after_last_token();
        let takes_comma = !has_comma && self.covers.len() > first_cover;
        self.expect(Kind::CloseParen);
        let end = self.lexer.previous_end;
        if self.is(Kind::Arrow) && !self.after_newline() {
            if takes_comma {
                self.lexer.pieces.insert(comma, Mark::Comma);
            }
            let parameters = self.covered_parameters(first_cover, start, end);
            return self.arrow(start, NONE, parameters, NONE, 0);
        }
        if self.is(Kind::Colon) && self.has_types {
            let is_sure = must_be_arrow || !self.in_consequent;
            let covers = self.covers[first_cover..].to_vec();
            let arrow = self.guess(|p| {
                p.bump();
                let returns = p.return_type();
                if !p.is(Kind::Arrow) || p.after_newline() {
                    return None;
                }
                let parameters = p.covered_parameters(first_cover, start, end);
                let arrow = p.arrow(start, NONE, parameters, returns, 0);
                (is_sure || p.is(Kind::Colon)).then_some(arrow)
            });
            if let Some(arrow) = arrow {
                if takes_comma {
                    self.lexer.pieces.insert(comma, Mark::Comma);
                }
                return arrow;
            }
            self.covers.truncate(first_cover);
            self.covers.extend(covers);
        }
        if must_be_arrow {
            self.fail("expected `=>` after these parameters");
            return NONE;
        }
        self.covered_expression(first_cover, start)
    }

    fn joined_default(&mut self, binding: u32, default: u32) -> u32 {
        let start = self.start();
        let mut node = self.node(Shape::Assignment, start);
        node.op = Kind::Assign;
        (node.a, node.b) = (binding, default);
        self.tree.add(node)
    }

    fn covered_expression(&mut self, first_cover: usize, open: u32) -> u32 {
        let covers = self.covers.split_off(first_cover);
        let id = if let [only] = covers.as_slice() {
            only.value
        } else {
            let mut items = Links::new();
            for cover in &covers {
                items.push(self.tree, cover.value);
            }
            if self.failed() {
                return NONE;
            }
            let start = self.tree.get(items.first).start;
            let end = covers.last().map_or(NONE, |last| last.value);
            let mut node = Node::new(Shape::Sequence, start, self.tree.get(end).end);
            node.a = items.first;
            self.tree.add(node)
        };
        self.flag(id, flag::PARENTHESIZED);
        if self.lexer.comments.is_empty() || id == NONE || !self.is_type_cast(open) {
            return id;
        }
        let mut node = self.node(Shape::Parenthesized, open);
        node.a = id;
        self.tree.add(node)
    }

    /// Whether a JSDoc comment right before `open` gives the parenthesized expression a type.
    fn is_type_cast(&self, open: u32) -> bool {
        let comments = &self.lexer.comments;
        let index = comments.partition_point(|comment| comment.start < open);
        let Some(comment) = index.checked_sub(1).map(|index| comments[index]) else {
            return false;
        };
        let source = self.lexer.source;
        let text = &source[comment.start as usize..comment.end as usize];
        source[comment.end as usize..open as usize]
            .trim_ascii()
            .is_empty()
            && text.starts_with(b"/**")
            && [&b"@type"[..], b"@satisfies"]
                .iter()
                .any(|tag| memchr::memmem::find(text, tag).is_some())
    }

    fn covered_parameters(&mut self, first_cover: usize, start: u32, end: u32) -> u32 {
        let mut items = Links::new();
        for index in first_cover..self.covers.len() {
            let cover = self.covers[index];
            if self.failed() || cover.value == NONE {
                return NONE;
            }
            let value = *self.tree.get(cover.value);
            let is_default = value.kind == Shape::Assignment
                && value.op == Kind::Assign
                && !value.has(flag::PARENTHESIZED);
            let (binding, default) = if is_default {
                (value.a, value.b)
            } else {
                (cover.value, NONE)
            };
            let shape = self.tree.kind(binding);
            if !matches!(shape, Some(Shape::Name | Shape::Object | Shape::Array)) {
                self.fail("a parameter of this arrow function is not a name or a pattern");
                return NONE;
            }
            let start = self.tree.get(binding).start - if cover.is_rest { 3 } else { 0 };
            let ends = [binding, cover.annotation, default];
            let ends = ends.into_iter().filter(|&id| id != NONE);
            let end = ends.map(|id| self.tree.get(id).end).max().unwrap_or(start);
            let mut node = Node::new(Shape::Parameter, start, end);
            (node.a, node.b, node.c) = (binding, cover.annotation, default);
            node.flags |= if cover.is_optional { flag::OPTIONAL } else { 0 };
            node.flags |= if cover.is_rest { flag::REST } else { 0 };
            let id = self.tree.add(node);
            items.push(self.tree, id);
        }
        self.covers.truncate(first_cover);
        let mut node = Node::new(Shape::Parameters, start, end);
        node.a = items.first;
        self.tree.add(node)
    }

    pub(super) fn arrow_from_name(&mut self, name: u32, flags: u32) -> u32 {
        let (start, end) = (self.tree.get(name).start, self.tree.get(name).end);
        let mut parameter = Node::new(Shape::Parameter, start, end);
        parameter.a = name;
        let mut parameters = Node::new(Shape::Parameters, start, end);
        parameters.a = self.tree.add(parameter);
        parameters.flags = flag::OPENED;
        let parameters = self.tree.add(parameters);
        self.arrow(start, NONE, parameters, NONE, flags)
    }

    fn arrow(&mut self, start: u32, types: u32, parameters: u32, returns: u32, flags: u32) -> u32 {
        let mut signature = self.node(Shape::Signature, start);
        (signature.a, signature.b, signature.c) = (types, parameters, returns);
        let signature = self.tree.add(signature);
        self.expect(Kind::Arrow);
        let body = if self.is(Kind::OpenBrace) {
            self.enclosed(Self::function_body)
        } else {
            self.assignment()
        };
        let mut node = self.node(Shape::ArrowFunction, start);
        (node.a, node.b) = (signature, body);
        node.flags = flags;
        self.tree.add(node)
    }

    fn typed_arrow(&mut self, start: u32, flags: u32) -> Option<u32> {
        let types = if self.is(Kind::Less) {
            self.type_parameters()
        } else {
            NONE
        };
        if !self.is(Kind::OpenParen) {
            return None;
        }
        let parameters = self.parameters();
        let returns = if self.has_types && self.eat(Kind::Colon) {
            self.return_type()
        } else {
            NONE
        };
        let is_arrow = self.is(Kind::Arrow) && !self.after_newline();
        is_arrow.then(|| self.arrow(start, types, parameters, returns, flags))
    }

    pub(super) fn async_expression(&mut self) -> u32 {
        let start = self.start();
        if self.peek(|p| p.is_word(Word::Function) && !p.after_newline()) {
            self.bump();
            let function = self.function(flag::ASYNC);
            if function != NONE {
                self.tree.node(function).start = start;
            }
            return function;
        }
        let starts_arrow =
            self.peek(|p| matches!(p.kind(), Kind::OpenParen | Kind::Less) && !p.after_newline());
        if starts_arrow {
            let arrow = self.guess(|p| {
                p.bump();
                p.typed_arrow(start, flag::ASYNC)
            });
            return arrow.unwrap_or_else(|| self.leaf(Shape::Name));
        }
        let is_arrow = self.peek(|p| {
            let is_name = p.is(Kind::Word) && !p.after_newline();
            p.bump();
            is_name && p.is(Kind::Arrow)
        });
        if is_arrow {
            self.bump();
            let name = self.leaf(Shape::Name);
            let arrow = self.arrow_from_name(name, flag::ASYNC);
            if arrow != NONE {
                self.tree.node(arrow).start = start;
            }
            return arrow;
        }
        let name = self.leaf(Shape::Name);
        if self.is(Kind::Arrow) {
            return self.arrow_from_name(name, 0);
        }
        name
    }

    pub(super) fn arrow_or_assertion(&mut self) -> u32 {
        let start = self.start();
        if let Some(arrow) = self.guess(|p| p.typed_arrow(start, 0)) {
            return arrow;
        }
        self.bump();
        let annotation = self.type_();
        self.expect(Kind::Greater);
        let value = self.unary();
        let mut node = self.node(Shape::TypeAssertion, start);
        (node.a, node.b) = (annotation, value);
        self.tree.add(node)
    }

    pub(super) fn arrow_or_element(&mut self) -> u32 {
        let start = self.start();
        let has_type_parameters = self.has_types
            && self.peek(|p| {
                p.eat_word(Word::Const);
                let is_name = p.is(Kind::Word);
                p.bump();
                let is_parameter = matches!(p.kind(), Kind::Comma | Kind::Assign);
                is_name && (is_parameter || p.is_word(Word::Extends))
            });
        if has_type_parameters && let Some(arrow) = self.guess(|p| p.typed_arrow(start, 0)) {
            return arrow;
        }
        let element = self.element();
        self.bump();
        element
    }

    pub(super) fn function(&mut self, flags: u32) -> u32 {
        let start = self.start();
        let mut flags = flags;
        self.bump();
        if self.eat(Kind::Star) {
            flags |= flag::GENERATOR;
        }
        let name = if self.is(Kind::Word) {
            self.leaf(Shape::Name)
        } else {
            NONE
        };
        let signature = self.signature();
        let body = if self.is(Kind::OpenBrace) {
            self.enclosed(Self::function_body)
        } else if flags & flag::STATEMENT != 0 && self.has_types {
            self.semicolon();
            NONE
        } else {
            self.expect(Kind::OpenBrace);
            NONE
        };
        let mut node = self.node(Shape::Function, start);
        (node.a, node.b, node.c) = (name, signature, body);
        node.flags = flags;
        self.tree.add(node)
    }

    pub(super) fn method(&mut self, start: u32, key: u32, flags: u32, decorators: u32) -> u32 {
        let signature = self.signature();
        let body = if self.is(Kind::OpenBrace) {
            self.enclosed(Self::function_body)
        } else {
            NONE
        };
        let mut node = self.node(Shape::Method, start);
        (node.a, node.b, node.c, node.e) = (key, signature, body, decorators);
        node.flags = flags;
        self.tree.add(node)
    }

    pub(super) fn function_body(&mut self) -> u32 {
        let start = self.start();
        self.expect(Kind::OpenBrace);
        let first = self.statements(true);
        self.expect(Kind::CloseBrace);
        let mut node = self.node(Shape::Block, start);
        node.a = first;
        self.tree.add(node)
    }

    pub(super) fn signature(&mut self) -> u32 {
        let start = self.start();
        let types = if self.is(Kind::Less) && self.has_types {
            self.type_parameters()
        } else {
            NONE
        };
        let parameters = self.parameters();
        let returns = if self.has_types && self.eat(Kind::Colon) {
            self.return_type()
        } else {
            NONE
        };
        let mut node = self.node(Shape::Signature, start);
        (node.a, node.b, node.c) = (types, parameters, returns);
        self.tree.add(node)
    }

    pub(super) fn parameters(&mut self) -> u32 {
        let start = self.start();
        self.expect(Kind::OpenParen);
        let first = self.items(Kind::CloseParen, |p| {
            p.nested(|p| p.enclosed(Self::parameter))
        });
        let mut node = self.node(Shape::Parameters, start);
        node.a = first;
        self.tree.add(node)
    }

    pub(super) fn parameter(&mut self) -> u32 {
        let start = self.start();
        let decorators = if self.is(Kind::At) {
            self.decorators()
        } else {
            NONE
        };
        let mut flags = 0;
        while self.has_types {
            let modifier = match self.word() {
                Word::Public => flag::PUBLIC,
                Word::Private => flag::PRIVATE,
                Word::Protected => flag::PROTECTED,
                Word::Readonly => flag::READONLY,
                Word::Override => flag::OVERRIDE,
                _ => break,
            };
            let modifies =
                |p: &mut Self| matches!(p.kind(), Kind::Word | Kind::OpenBrace | Kind::OpenBracket);
            if !self.peek(modifies) {
                break;
            }
            flags |= modifier;
            self.bump();
        }
        if self.eat(Kind::Ellipsis) {
            flags |= flag::REST;
        }
        let binding = self.binding();
        if self.has_types && self.eat(Kind::Question) {
            flags |= flag::OPTIONAL;
        }
        let annotation = self.annotation();
        let default = if self.eat(Kind::Assign) {
            self.assignment()
        } else {
            NONE
        };
        let mut node = self.node(Shape::Parameter, start);
        (node.a, node.b, node.c, node.e) = (binding, annotation, default, decorators);
        node.flags = flags;
        self.tree.add(node)
    }

    pub(super) fn binding(&mut self) -> u32 {
        match self.kind() {
            Kind::OpenBrace => self.object(),
            Kind::OpenBracket => self.array(),
            Kind::Word if self.word().is_reserved() => {
                self.fail("a keyword cannot be a name here");
                NONE
            }
            _ => self.name(),
        }
    }

    pub(super) fn annotation(&mut self) -> u32 {
        if self.has_types && self.eat(Kind::Colon) {
            self.type_()
        } else {
            NONE
        }
    }
}
