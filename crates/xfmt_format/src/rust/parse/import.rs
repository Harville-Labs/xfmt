use super::{
    super::{
        token::Kind,
        tree::{FLAT, NONE, Shape},
    },
    LastComma, Mark, Parsed, Parser, flat_if,
};

impl Parser<'_> {
    /// Reads the rest of `use a::{b, c as d};`. The layout reads the tokens itself.
    pub(super) fn import(&mut self, mark: Mark) -> Parsed {
        self.bump();
        self.gap();
        let is_plain = self.import_tree()?;
        self.expect(Kind::Semi)?;
        Ok(self.close(mark, Shape::Import, flat_if(is_plain), NONE))
    }

    /// Returns whether the tree is a path that cannot be simplified.
    fn import_tree(&mut self) -> Parsed<bool> {
        self.eat(Kind::PathSep);
        let start = self.at;
        let mut is_plain = true;
        loop {
            match self.kind() {
                Kind::OpenBrace => {
                    is_plain = false;
                    self.enter()?;
                    self.bump();
                    self.list(Kind::CloseBrace, LastComma::Dropped, |parser| {
                        let mark = parser.mark();
                        parser.import_tree()?;
                        Ok(parser.close(mark, Shape::Leaf, FLAT, NONE))
                    })?;
                    self.bump();
                    self.leave();
                    return Ok(is_plain);
                }
                Kind::Star => {
                    self.bump();
                    return Ok(is_plain);
                }
                Kind::SelfValue => {
                    is_plain &= self.at == start;
                    self.bump();
                }
                Kind::Name | Kind::Super | Kind::Crate | Kind::SelfType => self.bump(),
                _ => return self.unexpected(),
            }
            if !self.is(Kind::PathSep) {
                break;
            }
            self.bump();
        }
        if self.is(Kind::As) {
            self.gap();
            self.bump();
            self.gap();
            if !self.eat(Kind::Underscore) {
                self.expect(Kind::Name)?;
            }
        }
        Ok(is_plain)
    }
}
