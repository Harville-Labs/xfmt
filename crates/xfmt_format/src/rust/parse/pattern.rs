use super::{
    super::{
        token::Kind,
        tree::{EXTRA, FLAT, NONE, Shape, TRAILING},
    },
    LastComma, Mark, Parsed, Parser,
    atom::FIELDS_WIDTH,
    expression::LIST_WIDTH,
    flat_if,
};

impl Parser<'_> {
    pub(super) fn pattern(&mut self) -> Parsed {
        let mut mark = self.mark();
        if matches!(self.kind(), Kind::Or) {
            if self.macro_depth > 0 {
                return self.unexpected();
            }
            self.bump_dropped();
            mark = self.mark();
        }
        let first = self.pattern_without_alternatives()?;
        if !self.is(Kind::Or) {
            return Ok(first);
        }
        self.waiting.push(first);
        while self.is(Kind::Or) {
            self.gap();
            self.bump();
            self.gap();
            let next = self.pattern_without_alternatives()?;
            self.waiting.push(next);
        }
        Ok(self.close(mark, Shape::PatternOr, FLAT, NONE))
    }

    pub(super) fn pattern_without_alternatives(&mut self) -> Parsed {
        self.enter()?;
        let mark = self.mark();
        let node = match self.kind() {
            Kind::Underscore | Kind::Not => {
                self.bump();
                self.close(mark, Shape::Leaf, FLAT, NONE)
            }
            Kind::DotDot if !self.starts_range_end(1) => {
                self.bump();
                self.close(mark, Shape::Leaf, FLAT, NONE)
            }
            Kind::DotDot | Kind::DotDotEq | Kind::DotDotDot => self.pattern_range(mark)?,
            Kind::And | Kind::AndAnd => {
                self.reference();
                let inner = self.pattern_without_alternatives()?;
                self.waiting.push(inner);
                self.close(mark, Shape::Prefix, FLAT, NONE)
            }
            Kind::OpenParen => self.tuple_pattern(mark)?,
            Kind::OpenBracket => {
                self.bump();
                let has_comma = self.list(Kind::CloseBracket, LastComma::Dropped, Self::pattern)?;
                let count = self.waiting.len() - mark.waiting;
                let width = self.width(mark.first + 1, self.at as u32);
                self.bump();
                let flags = flat_if(count < 2 || width <= LIST_WIDTH);
                let trailing = if has_comma { TRAILING } else { 0 };
                self.close(mark, Shape::Array, flags | trailing, mark.first)
            }
            Kind::Ref | Kind::Mut => self.named_pattern(mark)?,
            Kind::Number | Kind::Text | Kind::Character | Kind::Boolean | Kind::Minus => {
                let value = self.range_end()?;
                self.pattern_after(mark, value)?
            }
            Kind::Const if self.peek(1) == Kind::OpenBrace => self.atom()?,
            Kind::Name if self.is_plain_binding() => self.named_pattern(mark)?,
            _ => {
                let path = self.path(false)?;
                self.pattern_after(mark, path)?
            }
        };
        self.leave();
        Ok(node)
    }

    fn is_plain_binding(&self) -> bool {
        !matches!(
            self.peek(1),
            Kind::PathSep
                | Kind::OpenParen
                | Kind::OpenBrace
                | Kind::DotDot
                | Kind::DotDotEq
                | Kind::DotDotDot
                | Kind::Lt
        ) && !(self.peek(1) == Kind::Not
            && matches!(
                self.peek(2),
                Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace
            ))
            && !(self.is_name(b"box") && self.peek(1) == Kind::Name)
    }

    fn starts_range_end(&self, ahead: usize) -> bool {
        matches!(
            self.peek(ahead),
            Kind::Number
                | Kind::Text
                | Kind::Character
                | Kind::Minus
                | Kind::Name
                | Kind::SelfType
                | Kind::SelfValue
                | Kind::Super
                | Kind::Crate
                | Kind::PathSep
                | Kind::Lt
        )
    }

    fn pattern_range(&mut self, mark: Mark) -> Parsed {
        let flags = if self.waiting.len() > mark.waiting {
            FLAT | EXTRA
        } else {
            FLAT
        };
        let op = self.at as u32;
        self.bump();
        if self.starts_range_end(0) {
            let end = self.range_end()?;
            self.waiting.push(end);
        }
        Ok(self.close(mark, Shape::Range, flags, op))
    }

    fn range_end(&mut self) -> Parsed {
        let mark = self.mark();
        match self.kind() {
            Kind::Minus => {
                self.bump();
                let value = self.literal();
                self.waiting.push(value);
                Ok(self.close(mark, Shape::Prefix, FLAT, NONE))
            }
            Kind::Number | Kind::Text | Kind::Character | Kind::Boolean => Ok(self.literal()),
            _ => self.path(false),
        }
    }

    fn pattern_after(&mut self, mark: Mark, start: u32) -> Parsed {
        self.waiting.push(start);
        match self.kind() {
            Kind::DotDot | Kind::DotDotEq | Kind::DotDotDot => self.pattern_range(mark),
            Kind::OpenParen => {
                let op = self.at as u32;
                self.bump();
                let has_comma = self.list(Kind::CloseParen, LastComma::Dropped, Self::pattern)?;
                self.bump();
                let trailing = if has_comma { TRAILING } else { 0 };
                let flags = FLAT | EXTRA | trailing;
                Ok(self.close(mark, Shape::PatternTupleStruct, flags, op))
            }
            Kind::OpenBrace => self.struct_pattern(mark),
            Kind::Not => {
                self.waiting.pop();
                self.macro_call(start)
            }
            _ => {
                self.waiting.pop();
                Ok(start)
            }
        }
    }

    fn tuple_pattern(&mut self, mark: Mark) -> Parsed {
        self.bump();
        let has_comma = self.list(Kind::CloseParen, LastComma::KeptAlone, Self::pattern)?;
        let count = self.waiting.len() - mark.waiting;
        self.bump();
        let is_rest = count == 1 && {
            let only = self.tree.node(self.waiting[mark.waiting]);
            self.tokens[only.first as usize].kind == Kind::DotDot && only.shape == Shape::Leaf
        };
        if count == 1 && !has_comma && !is_rest {
            return Ok(self.close(mark, Shape::Paren, FLAT, mark.first));
        }
        let trailing = if has_comma { TRAILING } else { 0 };
        let flags = flat_if(!(is_rest && has_comma)) | trailing;
        Ok(self.close(mark, Shape::PatternTupleStruct, flags, mark.first))
    }

    fn struct_pattern(&mut self, mark: Mark) -> Parsed {
        let op = self.at as u32;
        self.gap();
        self.bump();
        if self.eat(Kind::CloseBrace) {
            return Ok(self.close(mark, Shape::PatternStruct, FLAT, op));
        }
        self.gap();
        let has_comma = self.list(Kind::CloseBrace, LastComma::Dropped, Self::pattern_field)?;
        let width = self.width(op + 1, self.at as u32);
        self.gap();
        self.bump();
        let trailing = if has_comma { TRAILING } else { 0 };
        let flags = flat_if(width <= FIELDS_WIDTH) | trailing;
        Ok(self.close(mark, Shape::PatternStruct, flags, op))
    }

    fn pattern_field(&mut self) -> Parsed {
        let mut mark = self.mark();
        self.outer_attributes()?;
        mark.head = self.at as u32;
        if self.eat(Kind::DotDot) {
            return Ok(self.close(mark, Shape::Leaf, FLAT, NONE));
        }
        let mut op = NONE;
        if matches!(self.kind(), Kind::Name | Kind::Number) && self.peek(1) == Kind::Colon {
            self.bump();
            op = self.at as u32;
            self.bump();
            self.gap();
        }
        let pattern = self.pattern()?;
        self.waiting.push(pattern);
        Ok(self.close(mark, Shape::PatternField, FLAT, op))
    }

    /// Reads `ref mut name @ pattern`.
    fn named_pattern(&mut self, mark: Mark) -> Parsed {
        while matches!(self.kind(), Kind::Ref | Kind::Mut) {
            self.bump();
            self.gap();
        }
        if !matches!(self.kind(), Kind::Name | Kind::SelfValue) {
            return self.unexpected();
        }
        self.bump();
        let mut op = NONE;
        if self.is(Kind::At) {
            op = self.at as u32;
            self.gap();
            self.bump();
            self.gap();
            let pattern = self.pattern_without_alternatives()?;
            self.waiting.push(pattern);
        }
        Ok(self.close(mark, Shape::PatternName, FLAT, op))
    }
}
