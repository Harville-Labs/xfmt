use super::{
    super::{
        token::Kind,
        tree::{EXTRA, FLAT, Id, NONE, Shape, TRAILING},
    },
    LastComma, Mark, Parsed, Parser,
    expression::LIST_WIDTH,
    flat_if,
};

impl Parser<'_> {
    pub(super) fn type_(&mut self) -> Parsed {
        self.type_with(true)
    }

    /// Reads a type where `+` cannot add another bound.
    pub(super) fn type_without_bounds(&mut self) -> Parsed {
        self.type_with(false)
    }

    fn type_with(&mut self, bounds: bool) -> Parsed {
        self.enter()?;
        let mark = self.mark();
        let node = match self.kind() {
            Kind::OpenParen => self.tuple_type(mark, bounds)?,
            Kind::Not | Kind::Underscore | Kind::DotDotDot => {
                self.bump();
                self.close(mark, Shape::Leaf, FLAT, NONE)
            }
            Kind::Star => {
                self.bump();
                if !matches!(self.kind(), Kind::Const | Kind::Mut) {
                    return self.unexpected();
                }
                self.bump();
                self.gap();
                let target = self.type_without_bounds()?;
                self.waiting.push(target);
                self.close(mark, Shape::Prefix, FLAT, NONE)
            }
            Kind::And | Kind::AndAnd => {
                self.bump();
                if self.eat(Kind::Lifetime) {
                    self.gap();
                }
                if self.eat(Kind::Mut) {
                    self.gap();
                }
                let target = self.type_without_bounds()?;
                self.waiting.push(target);
                self.close(mark, Shape::Prefix, FLAT, NONE)
            }
            Kind::OpenBracket => {
                self.bump();
                let element = self.type_()?;
                self.waiting.push(element);
                let mut shape = Shape::Slice;
                if self.eat(Kind::Semi) {
                    self.gap();
                    let count = self.enclosed()?;
                    self.waiting.push(count);
                    shape = Shape::Repeat;
                }
                self.expect(Kind::CloseBracket)?;
                self.close(mark, shape, FLAT, mark.first)
            }
            Kind::Fn | Kind::Unsafe | Kind::Extern => self.function_pointer(mark)?,
            Kind::For if self.is_function_pointer_binder() => self.function_pointer(mark)?,
            Kind::Impl | Kind::Dyn => {
                self.bump();
                self.gap();
                self.bounds_from(mark, bounds)?
            }
            Kind::For | Kind::Question | Kind::Lifetime => self.bounds_from(mark, bounds)?,
            _ => {
                let path = self.path(true)?;
                if self.is(Kind::Not) {
                    self.macro_call(path)?
                } else if bounds && self.is(Kind::Plus) {
                    let first = self.mark_at(path);
                    let bound = self.close(first, Shape::Bound, FLAT, NONE);
                    self.waiting.push(bound);
                    self.more_bounds(mark)?
                } else {
                    path
                }
            }
        };
        self.leave();
        Ok(node)
    }

    fn is_function_pointer_binder(&self) -> bool {
        let mut ahead = 2;
        while !matches!(self.peek(ahead), Kind::Gt | Kind::End) {
            ahead += 1;
        }
        matches!(self.peek(ahead + 1), Kind::Fn | Kind::Unsafe | Kind::Extern)
    }

    fn tuple_type(&mut self, mark: Mark, bounds: bool) -> Parsed {
        self.bump();
        let has_comma = self.list(Kind::CloseParen, LastComma::KeptAlone, Self::type_)?;
        let count = self.waiting.len() - mark.waiting;
        let width = self.width(mark.first + 1, self.at as u32);
        self.bump();
        if count != 1 || has_comma {
            let trailing = if has_comma { TRAILING } else { 0 };
            let flags = flat_if(count < 2 || width <= LIST_WIDTH) | trailing;
            return Ok(self.close(mark, Shape::Tuple, flags, mark.first));
        }
        if bounds && self.is(Kind::Plus) {
            let bound = self.close(mark, Shape::Bound, FLAT, NONE);
            self.waiting.push(bound);
            return self.more_bounds(mark);
        }
        Ok(self.close(mark, Shape::Paren, FLAT, mark.first))
    }

    fn function_pointer(&mut self, mark: Mark) -> Parsed {
        if self.eat(Kind::For) {
            let binder = self.generic_parameters()?;
            self.waiting.push(binder);
            self.gap();
        }
        if self.eat(Kind::Unsafe) {
            self.gap();
        }
        let is_foreign = self.is(Kind::Extern);
        let mut flags = FLAT;
        if self.eat(Kind::Extern) {
            self.gap();
            if self.eat(Kind::Text) {
                self.gap();
            } else {
                flags = 0;
            }
        }
        debug_assert!(is_foreign || flags == FLAT);
        self.expect(Kind::Fn)?;
        let arguments = self.function_arguments(Self::pointer_input)?;
        self.waiting.push(arguments);
        Ok(self.close(mark, Shape::FunctionPointer, flags, NONE))
    }

    /// Reads `(A, B) -> C`.
    fn function_arguments(&mut self, input: fn(&mut Self) -> Parsed) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::OpenParen)?;
        let has_comma = self.list(Kind::CloseParen, LastComma::Dropped, input)?;
        self.bump();
        let mut flags = FLAT | if has_comma { TRAILING } else { 0 };
        if self.is(Kind::Arrow) {
            self.gap();
            self.bump();
            self.gap();
            let output = self.type_without_bounds()?;
            self.waiting.push(output);
            flags |= EXTRA;
        }
        Ok(self.close(mark, Shape::FunctionArguments, flags, mark.first))
    }

    fn pointer_input(&mut self) -> Parsed {
        let mut mark = self.mark();
        self.outer_attributes()?;
        mark.head = self.at as u32;
        let has_name = self.peek(1) == Kind::Colon
            && (self.is(Kind::Name) || self.is(Kind::Underscore) || self.is(Kind::SelfValue));
        let mut op = NONE;
        if has_name {
            let pattern = self.pattern_without_alternatives()?;
            self.waiting.push(pattern);
            op = self.at as u32;
            self.bump();
            self.gap();
        }
        let kind = self.type_()?;
        self.waiting.push(kind);
        Ok(self.close(mark, Shape::Parameter, FLAT, op))
    }

    /// Reads a path. In a type, `::` before generic arguments is left out.
    pub(super) fn path(&mut self, in_type: bool) -> Parsed {
        let mark = self.mark();
        if self.eat(Kind::Lt) {
            let kind = self.type_()?;
            self.waiting.push(kind);
            if self.is(Kind::As) {
                self.gap();
                self.bump();
                self.gap();
                let path = self.path(true)?;
                self.waiting.push(path);
            }
            self.expect(Kind::Gt)?;
            self.expect(Kind::PathSep)?;
        } else {
            self.eat(Kind::PathSep);
        }
        loop {
            match self.kind() {
                Kind::Name | Kind::SelfValue | Kind::SelfType | Kind::Super | Kind::Crate => {
                    self.bump()
                }
                _ => return self.unexpected(),
            }
            if in_type {
                self.type_segment()?;
            } else if self.is(Kind::PathSep) && self.peek(1) == Kind::Lt {
                self.bump();
                let generics = self.generic_arguments()?;
                self.waiting.push(generics);
            }
            let continues =
                self.is(Kind::PathSep) && !matches!(self.peek(1), Kind::OpenBrace | Kind::Star);
            if !continues {
                return Ok(self.close(mark, Shape::Path, FLAT, NONE));
            }
            self.bump();
        }
    }

    fn type_segment(&mut self) -> Parsed<()> {
        let is_comparison = self.peek(1) == Kind::Eq && self.is_joined(1);
        let is_generic = self.is(Kind::Lt) && !is_comparison
            || self.is(Kind::PathSep) && matches!(self.peek(1), Kind::Lt | Kind::OpenParen);
        if is_generic {
            if self.is(Kind::PathSep) {
                if self.macro_depth > 0 {
                    self.bump();
                } else {
                    self.bump_dropped();
                }
            }
            if self.is(Kind::OpenParen) {
                return self.fn_segment();
            }
            if self.peek(1) == Kind::Gt && self.macro_depth == 0 {
                self.bump_dropped();
                self.bump_dropped();
                return Ok(());
            }
            let generics = self.generic_arguments()?;
            self.waiting.push(generics);
        } else if self.is(Kind::OpenParen) {
            return self.fn_segment();
        }
        Ok(())
    }

    fn fn_segment(&mut self) -> Parsed<()> {
        if self.peek(1) == Kind::DotDot && self.peek(2) == Kind::CloseParen {
            self.bump();
            self.bump();
            self.bump();
            return Ok(());
        }
        let arguments = self.function_arguments(Self::type_)?;
        self.waiting.push(arguments);
        Ok(())
    }

    pub(super) fn bounds(&mut self) -> Parsed {
        let mark = self.mark();
        self.bounds_from(mark, true)
    }

    fn bounds_from(&mut self, mark: Mark, continues: bool) -> Parsed {
        let first = self.bound()?;
        self.waiting.push(first);
        if continues {
            return self.more_bounds(mark);
        }
        Ok(self.close(mark, Shape::Bounds, FLAT, NONE))
    }

    fn more_bounds(&mut self, mark: Mark) -> Parsed {
        while self.is(Kind::Plus) {
            self.gap();
            self.bump();
            self.gap();
            let next = self.bound()?;
            self.waiting.push(next);
        }
        Ok(self.close(mark, Shape::Bounds, FLAT, NONE))
    }

    fn bound(&mut self) -> Parsed<Id> {
        let mark = self.mark();
        if self.eat(Kind::Lifetime) {
            return Ok(self.close(mark, Shape::Leaf, FLAT, NONE));
        }
        if self.eat(Kind::Use) {
            let captured = self.generic_arguments()?;
            self.waiting.push(captured);
            return Ok(self.close(mark, Shape::Bound, FLAT, NONE));
        }
        let is_wrapped = self.eat(Kind::OpenParen);
        if self.eat(Kind::Tilde) {
            self.expect(Kind::Const)?;
            self.gap();
        }
        if self.is(Kind::OpenBracket) && self.peek(1) == Kind::Const {
            self.bump();
            self.bump();
            self.expect(Kind::CloseBracket)?;
            self.gap();
        }
        while matches!(self.kind(), Kind::Const | Kind::Async) {
            self.bump();
            self.gap();
        }
        if matches!(self.kind(), Kind::Question | Kind::Not) {
            self.bump();
        }
        if self.eat(Kind::For) {
            let binder = self.generic_parameters()?;
            self.waiting.push(binder);
            self.gap();
        }
        let path = self.path(true)?;
        self.waiting.push(path);
        if is_wrapped {
            self.expect(Kind::CloseParen)?;
        }
        Ok(self.close(mark, Shape::Bound, FLAT, NONE))
    }
}
