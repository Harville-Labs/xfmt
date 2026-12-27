use super::{
    super::{token::Kind, tree::Node},
    Parsed, Parser,
};

impl Parser<'_> {
    pub(super) fn attribute(&mut self) -> Parsed {
        let mark = self.mark();
        self.advance();
        if self.take(Kind::LeftSquare) {
            while self.peek() != Kind::RightSquare {
                self.name()?;
                if matches!(
                    self.peek(),
                    Kind::LeftParen | Kind::LeftBrace | Kind::String
                ) {
                    self.arguments()?;
                }
                if !self.take(Kind::Comma) {
                    break;
                }
            }
            self.expect(Kind::RightSquare, "`]` should end these attributes")?;
        } else {
            self.name()?;
        }
        self.finish(mark, Node::Attribute);
        Ok(())
    }

    /// Reads everything after the name of a function.
    pub(super) fn function_body(&mut self) -> Parsed {
        let mark = self.mark();
        if self.peek() == Kind::Less {
            self.generics()?;
        }
        self.parameters()?;
        let result = self.mark();
        if self.take(Kind::Colon) {
            self.type_()?;
            self.finish(result, Node::ReturnType);
        }
        self.block()?;
        self.expect(Kind::End, "`end` should end this function")?;
        self.finish(mark, Node::Body);
        Ok(())
    }

    fn parameters(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::LeftParen, "`(` should follow this function")?;
        while self.peek() != Kind::RightParen {
            let parameter = self.mark();
            if !self.take(Kind::Dots) {
                self.name()?;
            }
            if self.take(Kind::Colon) {
                self.type_()?;
            }
            self.finish(parameter, Node::Parameter);
            if !self.take(Kind::Comma) {
                break;
            }
            if self.peek() == Kind::RightParen {
                return self.error("a name should stand here");
            }
        }
        self.expect(Kind::RightParen, "`)` should end these parameters")?;
        self.finish(mark, Node::Parameters);
        Ok(())
    }
}
