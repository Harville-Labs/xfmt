use super::{
    super::{
        token::{Kind, MULTILINE},
        tree::{EXTRA, FLAT, Id, NONE, Shape, TRAILING},
    },
    LastComma, Mark, Parsed, Parser,
    expression::LIST_WIDTH,
    flat_if,
};

/// The widest list of fields that stays on one line in a struct literal or pattern.
pub(in super::super) const FIELDS_WIDTH: usize = 18;

/// The widest `if a { b } else { c }` that stays on one line.
const IF_WIDTH: usize = 50;

impl Parser<'_> {
    pub(super) fn atom(&mut self) -> Parsed {
        let mark = self.mark();
        match self.kind() {
            Kind::Number | Kind::Text | Kind::Character | Kind::Boolean => Ok(self.literal()),
            Kind::OpenParen => self.parenthesized(),
            Kind::OpenBracket => self.array(),
            Kind::OpenBrace => self.block_expression(),
            Kind::If => self.if_expression(),
            Kind::Match => self.match_expression(),
            Kind::Unsafe | Kind::Async | Kind::Const | Kind::Lifetime => self.prefixed_block(),
            Kind::While | Kind::For | Kind::Loop => self.repeated_block(),
            Kind::Continue => {
                self.bump();
                if self.is(Kind::Lifetime) {
                    self.gap();
                    self.bump();
                }
                Ok(self.close(mark, Shape::Leaf, FLAT, NONE))
            }
            Kind::Underscore => {
                self.bump();
                Ok(self.close(mark, Shape::Leaf, FLAT, NONE))
            }
            Kind::Name if self.starts_named_block() => self.prefixed_block(),
            _ => self.path_expression(),
        }
    }

    fn starts_named_block(&self) -> bool {
        let is_next = |ahead: usize| self.peek(ahead) == Kind::OpenBrace;
        self.allows_struct && (self.is_name(b"try") || self.is_name(b"gen")) && is_next(1)
            || self.is_name(b"gen") && self.peek(1) == Kind::Move && is_next(2)
    }

    pub(super) fn literal(&mut self) -> Id {
        let mark = self.mark();
        let is_flat = !self.tokens[self.at].has(MULTILINE);
        self.bump();
        self.close(mark, Shape::Literal, flat_if(is_flat), NONE)
    }

    fn parenthesized(&mut self) -> Parsed {
        let mark = self.mark();
        self.bump();
        let last = self.last_comma(LastComma::KeptAlone);
        let has_comma = self.list(Kind::CloseParen, last, Self::enclosed)?;
        let count = self.waiting.len() - mark.waiting;
        let width = self.width(mark.first + 1, self.at as u32);
        self.bump();
        if count != 1 || has_comma {
            let trailing = if has_comma { TRAILING } else { 0 };
            let flags = flat_if(count < 2 || width <= LIST_WIDTH) | trailing;
            return Ok(self.close(mark, Shape::Tuple, flags, mark.first));
        }
        let inner = self.tree.node(self.waiting[mark.waiting]);
        let last = self.at - 2;
        let is_nested = inner.shape == Shape::Paren
            && inner.first == inner.head
            && self.macro_depth == 0
            && self.tokens[inner.first as usize].comments
                == self.tokens[mark.first as usize].comments
            && self.tokens[last + 1].comments == self.tokens[last].comments;
        let drops = is_nested && inner.has(FLAT) && inner.end - inner.first < 2 * LIST_WIDTH as u32;
        if drops {
            self.drop_pair(inner.first as usize, last);
            self.at -= 1;
            self.bump();
        }
        let flags = if is_nested {
            flat_if(drops) | EXTRA
        } else {
            FLAT
        };
        Ok(self.close(mark, Shape::Paren, flags, mark.first))
    }

    fn array(&mut self) -> Parsed {
        let mark = self.mark();
        self.bump();
        if self.eat(Kind::CloseBracket) {
            return Ok(self.close(mark, Shape::Array, FLAT, mark.first));
        }
        let first = self.enclosed()?;
        self.waiting.push(first);
        if self.is(Kind::Semi) {
            self.bump();
            self.gap();
            let count = self.enclosed()?;
            self.waiting.push(count);
            self.expect(Kind::CloseBracket)?;
            return Ok(self.close(mark, Shape::Repeat, FLAT, mark.first));
        }
        let last = self.last_comma(LastComma::Dropped);
        let mut has_comma = false;
        if self.is(Kind::Comma) {
            has_comma = self.peek(1) == Kind::CloseBracket;
            if has_comma && last == LastComma::Dropped {
                self.bump_dropped();
            } else {
                self.bump();
            }
            if !has_comma {
                self.gap();
                has_comma = self.list(Kind::CloseBracket, last, Self::enclosed)?;
            }
        }
        let width = self.width(mark.first + 1, self.at as u32);
        let fits = self.fits_in_row(mark.waiting, width);
        self.expect(Kind::CloseBracket)?;
        let trailing = if has_comma { TRAILING } else { 0 };
        let flags = flat_if(fits) | trailing;
        Ok(self.close(mark, Shape::Array, flags, mark.first))
    }

    fn path_expression(&mut self) -> Parsed {
        let mark = self.mark();
        let path = self.path(false)?;
        if self.is(Kind::Not) && !self.is_joined_equals() {
            return self.macro_call(path);
        }
        if self.is(Kind::OpenBrace) && self.allows_struct {
            self.waiting.push(path);
            return self.struct_literal(mark);
        }
        Ok(path)
    }

    fn is_joined_equals(&self) -> bool {
        !matches!(
            self.peek(1),
            Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace
        )
    }

    fn struct_literal(&mut self, mark: Mark) -> Parsed {
        let op = self.at as u32;
        self.gap();
        self.bump();
        if self.eat(Kind::CloseBrace) {
            return Ok(self.close(mark, Shape::StructLiteral, FLAT, op));
        }
        self.gap();
        let has_comma = self.list(Kind::CloseBrace, LastComma::Dropped, Self::field_value)?;
        let width = self.width(op + 1, self.at as u32);
        self.gap();
        self.bump();
        let trailing = if has_comma { TRAILING } else { 0 };
        let flags = flat_if(width <= FIELDS_WIDTH) | trailing;
        Ok(self.close(mark, Shape::StructLiteral, flags, op))
    }

    fn field_value(&mut self) -> Parsed {
        let mut mark = self.mark();
        self.outer_attributes()?;
        mark.head = self.at as u32;
        if self.eat(Kind::DotDot) {
            if !self.is(Kind::CloseBrace) {
                let base = self.enclosed()?;
                self.waiting.push(base);
            }
            return Ok(self.close(mark, Shape::Base, FLAT, NONE));
        }
        if !self.is(Kind::Name) && !self.is(Kind::Number) {
            return self.unexpected();
        }
        self.bump();
        let mut op = NONE;
        if self.is(Kind::Colon) {
            op = self.at as u32;
            self.bump();
            self.gap();
            let value = self.enclosed()?;
            self.waiting.push(value);
        }
        Ok(self.close(mark, Shape::FieldInit, FLAT, op))
    }

    fn if_expression(&mut self) -> Parsed {
        let mark = self.mark();
        let mut has_else = false;
        loop {
            self.bump();
            self.gap();
            let condition = self.before_block()?;
            self.waiting.push(condition);
            self.gap();
            let block = self.block_expression()?;
            self.waiting.push(block);
            if !self.is(Kind::Else) {
                break;
            }
            self.gap();
            self.bump();
            self.gap();
            if self.is(Kind::If) {
                continue;
            }
            let block = self.block_expression()?;
            self.waiting.push(block);
            has_else = true;
            break;
        }
        let kids = &self.waiting[mark.waiting..];
        let is_short = has_else
            && kids.len() == 3
            && self.width(mark.first, self.at as u32) <= IF_WIDTH
            && self.tree.kids(kids[1]).len() == 1
            && self.tree.kids(kids[2]).len() == 1;
        let flags = flat_if(is_short) | if has_else { EXTRA } else { 0 };
        Ok(self.close(mark, Shape::If, flags, NONE))
    }

    fn repeated_block(&mut self) -> Parsed {
        let mark = self.mark();
        self.repeated_block_from(mark)
    }

    fn repeated_block_from(&mut self, mark: Mark) -> Parsed {
        let op = self.at as u32;
        let shape = match self.kind() {
            Kind::While => Shape::While,
            Kind::For => Shape::For,
            _ => Shape::Loop,
        };
        self.bump();
        self.gap();
        if shape == Shape::For {
            if self.eat(Kind::Await) {
                self.gap();
            }
            let pattern = self.pattern()?;
            self.waiting.push(pattern);
            self.gap();
            self.expect(Kind::In)?;
            self.gap();
        }
        if shape != Shape::Loop {
            let value = self.before_block()?;
            self.waiting.push(value);
            self.gap();
        }
        let block = self.block_expression()?;
        self.waiting.push(block);
        let is_empty = self.tree.kids(block).is_empty();
        Ok(self.close(mark, shape, flat_if(is_empty), op))
    }

    fn prefixed_block(&mut self) -> Parsed {
        let mark = self.mark();
        if self.eat(Kind::Lifetime) {
            self.expect(Kind::Colon)?;
            self.gap();
            if matches!(self.kind(), Kind::While | Kind::For | Kind::Loop) {
                return self.repeated_block_from(mark);
            }
        }
        while !self.is(Kind::OpenBrace) {
            let is_word = matches!(
                self.kind(),
                Kind::Unsafe | Kind::Async | Kind::Const | Kind::Move | Kind::Name
            );
            if !is_word || self.at as u32 - mark.first > 4 {
                return self.unexpected();
            }
            self.bump();
            self.gap();
        }
        self.block_from(mark)
    }

    fn match_expression(&mut self) -> Parsed {
        let mark = self.mark();
        self.bump();
        self.gap();
        let value = self.before_block()?;
        self.waiting.push(value);
        self.gap();
        let op = self.at as u32;
        self.expect(Kind::OpenBrace)?;
        if self.eat(Kind::CloseBrace) {
            return Ok(self.close(mark, Shape::Match, FLAT, op));
        }
        self.inner_attributes()?;
        let outer = std::mem::replace(&mut self.allows_struct, true);
        while !self.is(Kind::CloseBrace) {
            let arm = self.arm()?;
            self.waiting.push(arm);
        }
        self.allows_struct = outer;
        self.bump();
        Ok(self.close(mark, Shape::Match, 0, op))
    }

    fn arm(&mut self) -> Parsed {
        self.space = false;
        let mut mark = self.mark();
        self.outer_attributes()?;
        self.space = false;
        mark.head = self.at as u32;
        let pattern = self.pattern()?;
        self.waiting.push(pattern);
        self.gap();
        let mut flags = 0;
        if self.eat(Kind::If) {
            flags = EXTRA;
            self.gap();
            let guard = self.expression()?;
            self.waiting.push(guard);
            self.gap();
        }
        let op = self.at as u32;
        self.expect(Kind::FatArrow)?;
        self.gap();
        let body = self.arm_body()?;
        self.waiting.push(body);
        let node = self.close(mark, Shape::Arm, flags, op);
        let needs_comma = self.tree.node(body).shape != Shape::Block;
        if !self.eat(Kind::Comma) && needs_comma && !self.is(Kind::CloseBrace) {
            let ends_in_block = self.tokens[self.at - 1].kind == Kind::CloseBrace;
            if !ends_in_block {
                return self.unexpected();
            }
        }
        Ok(node)
    }

    fn arm_body(&mut self) -> Parsed {
        self.enter()?;
        let body = self.statement_expression()?;
        self.leave();
        Ok(body)
    }
}
