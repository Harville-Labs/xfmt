use super::{
    super::{
        token::Kind,
        tree::{EXTRA, FLAT, NONE, Shape, TRAILING},
    },
    LastComma, Mark, Parsed, Parser, flat_if,
};

impl Parser<'_> {
    pub(super) fn item(&mut self) -> Parsed {
        let mut mark = self.mark();
        if self.eat(Kind::Semi) {
            return Ok(self.close(mark, Shape::Empty, 0, mark.first));
        }
        self.outer_attributes()?;
        self.space = false;
        mark.head = self.at as u32;
        if self.starts_item() {
            return self.item_after(mark);
        }
        self.item_macro(mark)
    }

    fn item_macro(&mut self, mark: Mark) -> Parsed {
        let path = self.path(false)?;
        if !self.is(Kind::Not) {
            return self.unexpected();
        }
        let call = self.macro_call(path)?;
        self.waiting.push(call);
        let op = if self.is(Kind::Semi) {
            self.at as u32
        } else {
            NONE
        };
        self.eat(Kind::Semi);
        Ok(self.close(mark, Shape::ExpressionStatement, FLAT, op))
    }

    /// Whether an item starts here, and not an expression or a call to a macro.
    pub(super) fn starts_item(&self) -> bool {
        self.starts_item_at(0)
    }

    pub(super) fn starts_item_at(&self, ahead: usize) -> bool {
        let next = self.peek(ahead + 1);
        match self.peek(ahead) {
            Kind::Fn
            | Kind::Struct
            | Kind::Enum
            | Kind::Trait
            | Kind::Impl
            | Kind::Mod
            | Kind::Use
            | Kind::Extern
            | Kind::Type
            | Kind::Pub => true,
            Kind::Const => match next {
                Kind::Name | Kind::Underscore | Kind::Mut => true,
                Kind::Fn | Kind::Unsafe | Kind::Extern | Kind::Trait | Kind::Impl => true,
                Kind::Async => !matches!(self.peek(ahead + 2), Kind::Or | Kind::OrOr | Kind::Move),
                _ => false,
            },
            Kind::Static => matches!(next, Kind::Name | Kind::Mut | Kind::Underscore),
            Kind::Unsafe => next != Kind::OpenBrace,
            Kind::Async => matches!(next, Kind::Fn | Kind::Unsafe | Kind::Extern),
            Kind::Name => self.starts_contextual_item(ahead),
            _ => false,
        }
    }

    fn starts_contextual_item(&self, ahead: usize) -> bool {
        let next = self.peek(ahead + 1);
        match self.tokens[self.at + ahead].text(self.source) {
            b"union" => {
                next == Kind::Name
                    && matches!(
                        self.peek(ahead + 2),
                        Kind::OpenBrace | Kind::Lt | Kind::Where
                    )
            }
            b"auto" => next == Kind::Trait,
            b"macro" => next == Kind::Name,
            b"macro_rules" => next == Kind::Not && self.peek(ahead + 2) == Kind::Name,
            b"safe" => matches!(next, Kind::Fn | Kind::Static | Kind::Extern),
            b"default" => matches!(
                next,
                Kind::Fn | Kind::Impl | Kind::Const | Kind::Async | Kind::Unsafe | Kind::Type
            ),
            _ => false,
        }
    }

    pub(super) fn visibility(&mut self) -> Parsed<()> {
        if !self.eat(Kind::Pub) {
            return Ok(());
        }
        let is_keyword = |kind: Kind| matches!(kind, Kind::Crate | Kind::SelfValue | Kind::Super);
        if self.is(Kind::OpenParen) {
            let next = self.peek(1);
            if next == Kind::In {
                self.bump();
                if is_keyword(self.peek(1)) && self.peek(2) == Kind::CloseParen {
                    self.bump_dropped();
                } else {
                    self.bump();
                    self.gap();
                }
                self.path(false)?;
                self.expect(Kind::CloseParen)?;
            } else if is_keyword(next) && self.peek(2) == Kind::CloseParen {
                self.bump();
                self.bump();
                self.bump();
            }
        }
        self.gap();
        Ok(())
    }

    pub(super) fn item_after(&mut self, mark: Mark) -> Parsed {
        self.enter()?;
        let item = self.item_kind(mark)?;
        self.leave();
        Ok(item)
    }

    fn item_kind(&mut self, mark: Mark) -> Parsed {
        self.visibility()?;
        loop {
            let kind = self.kind();
            let is_qualifier = match kind {
                Kind::Async | Kind::Unsafe => true,
                Kind::Const => matches!(
                    self.peek(1),
                    Kind::Fn | Kind::Async | Kind::Unsafe | Kind::Extern | Kind::Trait | Kind::Impl
                ),
                Kind::Name => {
                    self.starts_contextual_item(0)
                        && !self.is_name(b"macro")
                        && !self.is_name(b"macro_rules")
                        && !self.is_name(b"union")
                }
                _ => false,
            };
            if !is_qualifier {
                break;
            }
            self.bump();
            self.gap();
        }
        let kind = self.kind();
        if kind == Kind::Name && self.is_name(b"macro_rules") {
            return self.macro_definition(mark);
        }
        if kind == Kind::Name && self.is_name(b"macro") {
            return self.modern_macro(mark);
        }
        if kind == Kind::Name && !self.is_name(b"union") {
            return self.item_macro(mark);
        }
        if kind == Kind::Use {
            return self.import(mark);
        }
        self.bump();
        if kind == Kind::Impl {
            return self.implementation(mark);
        }
        self.gap();
        match kind {
            Kind::Fn => self.function(mark),
            Kind::Struct | Kind::Name => self.structure(mark),
            Kind::Enum => self.enumeration(mark),
            Kind::Trait => self.trait_(mark),
            Kind::Mod => self.module(mark),
            Kind::Type => self.type_alias(mark),
            Kind::Const | Kind::Static => self.constant(mark),
            Kind::Extern => self.external(mark),
            _ => self.unexpected(),
        }
    }

    fn macro_definition(&mut self, mark: Mark) -> Parsed {
        self.bump();
        self.bump();
        self.gap();
        self.bump();
        let op = self.at as u32;
        if self.is(Kind::OpenBrace) {
            self.gap();
        }
        self.skip_group()?;
        self.eat(Kind::Semi);
        Ok(self.close(mark, Shape::MacroRules, 0, op))
    }

    fn modern_macro(&mut self, mark: Mark) -> Parsed {
        self.bump();
        self.gap();
        self.bump();
        while !self.is(Kind::OpenBrace) {
            if !self.is(Kind::OpenParen) {
                return self.unexpected();
            }
            self.skip_group()?;
        }
        self.skip_group()?;
        Ok(self.close(mark, Shape::Verbatim, 0, NONE))
    }

    fn external(&mut self, mark: Mark) -> Parsed {
        if self.eat(Kind::Crate) {
            self.gap();
            if !self.eat(Kind::SelfValue) {
                self.expect(Kind::Name)?;
            }
            if self.is(Kind::As) {
                self.gap();
                self.bump();
                self.gap();
                if !self.eat(Kind::Underscore) {
                    self.expect(Kind::Name)?;
                }
            }
            self.expect(Kind::Semi)?;
            return Ok(self.close(mark, Shape::ExternCrate, FLAT, NONE));
        }
        if self.eat(Kind::Text) {
            self.gap();
        }
        if self.eat(Kind::Fn) {
            self.gap();
            return self.function(mark);
        }
        let op = self.items_in_braces()?;
        Ok(self.close(mark, Shape::ForeignModule, 0, op))
    }

    /// Reads `{ items }` and returns the open brace.
    fn items_in_braces(&mut self) -> Parsed<u32> {
        let op = self.at as u32;
        self.gap();
        self.expect(Kind::OpenBrace)?;
        self.inner_attributes()?;
        while !self.is(Kind::CloseBrace) {
            self.space = false;
            let item = self.item()?;
            self.waiting.push(item);
        }
        self.bump();
        Ok(op)
    }

    fn module(&mut self, mark: Mark) -> Parsed {
        self.expect(Kind::Name)?;
        if self.eat(Kind::Semi) {
            return Ok(self.close(mark, Shape::Module, FLAT, NONE));
        }
        let op = self.items_in_braces()?;
        Ok(self.close(mark, Shape::Module, 0, op))
    }

    fn trait_(&mut self, mark: Mark) -> Parsed {
        self.expect(Kind::Name)?;
        self.optional_generics()?;
        if self.is(Kind::Eq) {
            self.gap();
            self.bump();
            self.gap();
            let bounds = self.bounds()?;
            self.waiting.push(bounds);
            self.optional_where()?;
            self.expect(Kind::Semi)?;
            return Ok(self.close(mark, Shape::TraitAlias, FLAT, NONE));
        }
        self.optional_bounds()?;
        self.optional_where()?;
        let op = self.items_in_braces()?;
        Ok(self.close(mark, Shape::Trait, 0, op))
    }

    fn optional_bounds(&mut self) -> Parsed<()> {
        let is_empty = matches!(
            self.peek(1),
            Kind::OpenBrace | Kind::Where | Kind::Eq | Kind::Semi
        );
        if self.is(Kind::Colon) && is_empty {
            self.bump_dropped();
        } else if self.eat(Kind::Colon) {
            self.gap();
            let bounds = self.bounds()?;
            self.waiting.push(bounds);
        }
        Ok(())
    }

    fn implementation(&mut self, mark: Mark) -> Parsed {
        let starts_generics = self.is(Kind::Lt)
            && (matches!(self.peek(1), Kind::Gt | Kind::Pound | Kind::Const)
                || matches!(self.peek(1), Kind::Name | Kind::Lifetime)
                    && matches!(
                        self.peek(2),
                        Kind::Gt | Kind::Comma | Kind::Colon | Kind::Eq
                    ));
        if starts_generics {
            self.optional_generics()?;
        }
        self.gap();
        if self.eat(Kind::Const) {
            self.gap();
        }
        if self.is(Kind::Not) && self.peek(1) != Kind::OpenBrace {
            self.bump();
        }
        let first = self.type_()?;
        self.waiting.push(first);
        let mut flags = 0;
        if self.is(Kind::For) {
            self.gap();
            self.bump();
            self.gap();
            let target = self.type_()?;
            self.waiting.push(target);
            flags = EXTRA;
        }
        self.optional_where()?;
        let op = self.items_in_braces()?;
        Ok(self.close(mark, Shape::Impl, flags, op))
    }

    fn type_alias(&mut self, mark: Mark) -> Parsed {
        self.expect(Kind::Name)?;
        self.optional_generics()?;
        self.optional_bounds()?;
        self.optional_where()?;
        let mut op = NONE;
        let mut flags = FLAT;
        if self.is(Kind::Eq) {
            op = self.at as u32;
            self.gap();
            self.bump();
            self.gap();
            let kind = self.type_()?;
            self.waiting.push(kind);
            flags |= EXTRA;
            self.optional_where()?;
        }
        self.expect(Kind::Semi)?;
        Ok(self.close(mark, Shape::TypeAlias, flags, op))
    }

    fn constant(&mut self, mark: Mark) -> Parsed {
        if self.eat(Kind::Mut) {
            self.gap();
        }
        if !self.eat(Kind::Underscore) {
            self.expect(Kind::Name)?;
        }
        if self.is(Kind::Colon) {
            self.bump();
            self.gap();
            let kind = self.type_()?;
            self.waiting.push(kind);
        }
        let mut op = NONE;
        let mut flags = FLAT;
        if self.is(Kind::Eq) {
            op = self.at as u32;
            self.gap();
            self.bump();
            self.gap();
            let value = self.expression()?;
            self.waiting.push(value);
            flags |= EXTRA;
        }
        self.expect(Kind::Semi)?;
        Ok(self.close(mark, Shape::Static, flags, op))
    }

    fn structure(&mut self, mark: Mark) -> Parsed {
        self.expect(Kind::Name)?;
        self.optional_generics()?;
        self.optional_where()?;
        let op = self.at as u32;
        if self.eat(Kind::Semi) {
            return Ok(self.close(mark, Shape::Struct, 0, NONE));
        }
        if self.is(Kind::OpenParen) {
            let trailing = self.tuple_fields()?;
            self.optional_where()?;
            self.expect(Kind::Semi)?;
            return Ok(self.close(mark, Shape::TupleStruct, trailing, op));
        }
        let trailing = self.named_fields()?;
        Ok(self.close(mark, Shape::Struct, trailing, op))
    }

    fn tuple_fields(&mut self) -> Parsed<u8> {
        self.bump();
        let has_comma = self.list(Kind::CloseParen, LastComma::Dropped, Self::field_definition)?;
        self.bump();
        Ok(if has_comma { TRAILING } else { 0 })
    }

    fn named_fields(&mut self) -> Parsed<u8> {
        self.gap();
        self.expect(Kind::OpenBrace)?;
        if self.eat(Kind::CloseBrace) {
            return Ok(0);
        }
        self.gap();
        let has_comma = self.list(Kind::CloseBrace, LastComma::Dropped, Self::field_definition)?;
        self.gap();
        self.bump();
        Ok(if has_comma { TRAILING } else { 0 })
    }

    fn field_definition(&mut self) -> Parsed {
        let mut mark = self.mark();
        self.outer_attributes()?;
        mark.head = self.at as u32;
        self.visibility()?;
        if self.eat(Kind::Unsafe) {
            self.gap();
        }
        let mut op = NONE;
        let has_name = matches!(self.kind(), Kind::Name | Kind::Underscore);
        if has_name && self.peek(1) == Kind::Colon {
            self.bump();
            op = self.at as u32;
            self.bump();
            self.gap();
        }
        let kind = self.type_()?;
        self.waiting.push(kind);
        if self.is(Kind::Eq) {
            self.gap();
            self.bump();
            self.gap();
            let value = self.expression()?;
            self.waiting.push(value);
        }
        Ok(self.close(mark, Shape::FieldDefinition, FLAT, op))
    }

    fn enumeration(&mut self, mark: Mark) -> Parsed {
        self.expect(Kind::Name)?;
        self.optional_generics()?;
        self.optional_where()?;
        let op = self.at as u32;
        self.gap();
        self.expect(Kind::OpenBrace)?;
        self.gap();
        let has_comma = self.list(Kind::CloseBrace, LastComma::Dropped, Self::variant)?;
        self.gap();
        self.bump();
        let trailing = if has_comma { TRAILING } else { 0 };
        Ok(self.close(mark, Shape::Enum, trailing, op))
    }

    fn variant(&mut self) -> Parsed {
        let mut mark = self.mark();
        self.outer_attributes()?;
        mark.head = self.at as u32;
        self.visibility()?;
        self.expect(Kind::Name)?;
        let op = self.at as u32;
        let (shape, mut flags, op) = match self.kind() {
            Kind::OpenParen => (Shape::TupleVariant, self.tuple_fields()?, op),
            Kind::OpenBrace => (Shape::Variant, self.named_fields()?, op),
            _ => (Shape::Variant, 0, NONE),
        };
        if self.is(Kind::Eq) {
            self.gap();
            self.bump();
            self.gap();
            let value = self.expression()?;
            self.waiting.push(value);
            flags |= EXTRA;
        }
        Ok(self.close(
            mark,
            shape,
            flags | flat_if(shape != Shape::Variant || op == NONE),
            op,
        ))
    }
}
