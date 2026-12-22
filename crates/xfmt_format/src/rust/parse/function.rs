use super::{
    super::{
        token::Kind,
        tree::{EXTRA, FLAT, NONE, Shape, TRAILING},
    },
    LastComma, Mark, Parsed, Parser,
};

impl Parser<'_> {
    /// Reads the rest of a function, from its name.
    pub(super) fn function(&mut self, mark: Mark) -> Parsed {
        self.expect(Kind::Name)?;
        self.optional_generics()?;
        let parameters = self.parameters()?;
        self.waiting.push(parameters);
        let mut flags = 0;
        if self.is(Kind::Arrow) {
            self.gap();
            self.bump();
            self.gap();
            let output = self.type_()?;
            self.waiting.push(output);
            flags = EXTRA;
        }
        self.optional_where()?;
        if self.eat(Kind::Semi) {
            return Ok(self.close(mark, Shape::Function, flags, NONE));
        }
        self.gap();
        let body = self.block_expression()?;
        self.waiting.push(body);
        Ok(self.close(mark, Shape::Function, flags, NONE))
    }

    pub(super) fn optional_generics(&mut self) -> Parsed<()> {
        if self.is(Kind::Lt) {
            let generics = self.generic_parameters()?;
            self.waiting.push(generics);
        }
        Ok(())
    }

    pub(super) fn optional_where(&mut self) -> Parsed<()> {
        if self.is(Kind::Where) {
            self.gap();
            let clause = self.where_clause()?;
            self.waiting.push(clause);
        }
        Ok(())
    }

    fn parameters(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::OpenParen)?;
        let has_comma = self.list(Kind::CloseParen, LastComma::Dropped, Self::parameter)?;
        self.bump();
        let trailing = if has_comma { TRAILING } else { 0 };
        Ok(self.close(mark, Shape::Parameters, FLAT | trailing, mark.first))
    }

    fn parameter(&mut self) -> Parsed {
        let mut mark = self.mark();
        self.outer_attributes()?;
        mark.head = self.at as u32;
        if self.eat(Kind::DotDotDot) {
            return Ok(self.close(mark, Shape::Leaf, FLAT, NONE));
        }
        if self.is(Kind::And) && self.is_reference_to_self() {
            self.bump();
            if self.eat(Kind::Lifetime) {
                self.gap();
            }
            if self.eat(Kind::Mut) {
                self.gap();
            }
            self.bump();
            return Ok(self.close(mark, Shape::Leaf, FLAT, NONE));
        }
        let start = self.checkpoint();
        if let Ok(pattern) = self.pattern_without_alternatives()
            && matches!(self.kind(), Kind::Colon | Kind::Comma | Kind::CloseParen)
        {
            let is_self = self.tokens[self.at - 1].kind == Kind::SelfValue;
            if self.is(Kind::Colon) || is_self {
                self.waiting.push(pattern);
                return self.parameter_type(mark);
            }
        }
        self.restore(start);
        let kind = self.type_()?;
        self.waiting.push(kind);
        Ok(self.close(mark, Shape::Parameter, FLAT, NONE))
    }

    fn parameter_type(&mut self, mark: Mark) -> Parsed {
        let mut op = NONE;
        if self.is(Kind::Colon) {
            op = self.at as u32;
            self.bump();
            self.gap();
            let kind = self.type_()?;
            self.waiting.push(kind);
        }
        Ok(self.close(mark, Shape::Parameter, FLAT, op))
    }

    fn is_reference_to_self(&self) -> bool {
        let mut ahead = 1;
        for kind in [Kind::Lifetime, Kind::Mut] {
            ahead += usize::from(self.peek(ahead) == kind);
        }
        self.peek(ahead) == Kind::SelfValue
            && matches!(self.peek(ahead + 1), Kind::Comma | Kind::CloseParen)
    }
}
