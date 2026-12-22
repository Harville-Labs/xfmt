use super::{
    super::{
        token::Kind,
        tree::{EXTRA, FLAT, NONE, Shape, TRAILING},
    },
    LastComma, Parsed, Parser,
};

impl Parser<'_> {
    /// Reads `<A, B = C>`.
    pub(super) fn generic_arguments(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::Lt)?;
        let has_comma = self.list(Kind::Gt, LastComma::Dropped, Self::generic_argument)?;
        self.bump();
        let trailing = if has_comma { TRAILING } else { 0 };
        Ok(self.close(mark, Shape::Generics, FLAT | trailing, mark.first))
    }

    fn generic_argument(&mut self) -> Parsed {
        let mark = self.mark();
        match self.kind() {
            Kind::Lifetime if self.peek(1) != Kind::Plus => {
                self.bump();
                return Ok(self.close(mark, Shape::Leaf, FLAT, NONE));
            }
            Kind::Number | Kind::Text | Kind::Character | Kind::Boolean => {
                return Ok(self.literal());
            }
            Kind::Minus => {
                self.bump();
                let value = self.literal();
                self.waiting.push(value);
                return Ok(self.close(mark, Shape::Prefix, FLAT, NONE));
            }
            Kind::OpenBrace => return self.block_expression(),
            _ => {}
        }
        let kind = self.type_()?;
        let is_binding = matches!(self.kind(), Kind::Eq | Kind::Colon);
        if !is_binding {
            return Ok(kind);
        }
        self.waiting.push(kind);
        let op = self.at as u32;
        if self.eat(Kind::Colon) {
            self.gap();
            let bounds = self.bounds()?;
            self.waiting.push(bounds);
        } else {
            self.gap();
            self.bump();
            self.gap();
            let value = match self.kind() {
                Kind::OpenBrace => self.block_expression()?,
                Kind::Number | Kind::Text | Kind::Character | Kind::Boolean => self.literal(),
                _ => self.type_()?,
            };
            self.waiting.push(value);
        }
        Ok(self.close(mark, Shape::Binding, FLAT, op))
    }

    /// Reads `<'a, T: Bound = Default, const N: usize>` where a name declares it.
    pub(super) fn generic_parameters(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::Lt)?;
        let has_comma = self.list(Kind::Gt, LastComma::Dropped, Self::generic_parameter)?;
        self.bump();
        let trailing = if has_comma { TRAILING } else { 0 };
        Ok(self.close(mark, Shape::Generics, FLAT | trailing, mark.first))
    }

    fn generic_parameter(&mut self) -> Parsed {
        let mut mark = self.mark();
        self.outer_attributes()?;
        mark.head = self.at as u32;
        let is_const = self.eat(Kind::Const);
        if is_const {
            self.gap();
        }
        if !matches!(self.kind(), Kind::Name | Kind::Lifetime) {
            return self.unexpected();
        }
        self.bump();
        let mut flags = FLAT;
        if self.eat(Kind::Colon) {
            self.gap();
            if is_const {
                let kind = self.type_()?;
                self.waiting.push(kind);
                flags |= EXTRA;
            } else if matches!(self.kind(), Kind::Comma | Kind::Gt | Kind::Eq) {
                return self.unexpected();
            } else {
                let bounds = self.bounds()?;
                self.waiting.push(bounds);
                flags |= EXTRA;
            }
        }
        let mut op = NONE;
        if self.is(Kind::Eq) {
            op = self.at as u32;
            self.gap();
            self.bump();
            self.gap();
            let value = if !is_const {
                self.type_()?
            } else if self.is(Kind::OpenBrace) {
                self.block_expression()?
            } else {
                self.atom()?
            };
            self.waiting.push(value);
        }
        Ok(self.close(mark, Shape::GenericParameter, flags, op))
    }

    /// Reads `where` and everything it says.
    pub(super) fn where_clause(&mut self) -> Parsed {
        let mark = self.mark();
        self.bump();
        self.gap();
        let ends = [Kind::OpenBrace, Kind::Semi, Kind::Eq, Kind::End];
        let mut trailing = 0;
        while !ends.contains(&self.kind()) {
            let predicate = self.where_predicate()?;
            self.waiting.push(predicate);
            trailing = 0;
            if !self.is(Kind::Comma) {
                break;
            }
            self.bump();
            self.gap();
            trailing = TRAILING;
        }
        self.space = false;
        Ok(self.close(mark, Shape::Where, trailing, NONE))
    }

    fn where_predicate(&mut self) -> Parsed {
        let mut mark = self.mark();
        self.outer_attributes()?;
        mark.head = self.at as u32;
        if self.is(Kind::Lifetime) {
            let subject = self.mark();
            self.bump();
            let lifetime = self.close(subject, Shape::Leaf, FLAT, NONE);
            self.waiting.push(lifetime);
        } else {
            if self.eat(Kind::For) {
                let binder = self.generic_parameters()?;
                self.waiting.push(binder);
                self.gap();
            }
            let subject = self.type_without_bounds()?;
            self.waiting.push(subject);
        }
        let op = self.at as u32;
        self.expect(Kind::Colon)?;
        let mut flags = FLAT;
        if !matches!(
            self.kind(),
            Kind::Comma | Kind::OpenBrace | Kind::Semi | Kind::Eq
        ) {
            self.gap();
            let bounds = self.bounds()?;
            self.waiting.push(bounds);
            flags |= EXTRA;
        }
        Ok(self.close(mark, Shape::WherePredicate, flags, op))
    }
}
