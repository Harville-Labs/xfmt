use super::{Matching, Node, Parsed, Parser};
use crate::swift::token::Kind;

impl Parser<'_> {
    pub(super) fn closure(&mut self) -> Parsed {
        self.nested(|parser| parser.matching(Matching::None, Self::closure_inside))
    }

    fn closure_inside(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::LeftBrace)?;
        let may_have_signature = self.is_any(&[
            Kind::At,
            Kind::LeftParen,
            Kind::LeftSquare,
            Kind::Wildcard,
            Kind::Identifier,
        ]);
        if may_have_signature && self.starts_closure_signature() {
            self.closure_signature()?;
        }
        self.statements(false)?;
        self.expect(Kind::RightBrace)?;
        self.finish(Node::Closure, mark);
        Ok(())
    }

    fn closure_signature(&mut self) -> Parsed {
        let mark = self.mark();
        self.attributes()?;
        if self.is(Kind::LeftSquare) {
            self.captures()?;
        }
        if !self.is_word("in") {
            if self.is(Kind::LeftParen) {
                self.closure_parameters()?;
            } else {
                self.shorthand_parameters()?;
            }
            self.effects()?;
            if self.is(Kind::Arrow) {
                self.return_clause(false)?;
            }
        }
        self.expect_word("in")?;
        self.finish(Node::ClosureSignature, mark);
        Ok(())
    }

    fn captures(&mut self) -> Parsed {
        let clause = self.mark();
        self.eat();
        let list = self.mark();
        while !self.is(Kind::RightSquare) {
            let capture = self.mark();
            let is_specifier = matches!(self.word(), "weak" | "unowned")
                && !self.peek_is(Kind::Equal)
                && !self.peek_is(Kind::Comma)
                && !self.peek_is(Kind::RightSquare);
            if is_specifier {
                self.eat();
                if self.is(Kind::LeftParen) {
                    self.eat();
                    self.expect(Kind::Identifier)?;
                    self.expect(Kind::RightParen)?;
                }
                self.finish(Node::CaptureSpecifier, capture);
            }
            if !self.is(Kind::Identifier) && !self.is_word("self") {
                return self.unexpected();
            }
            self.eat();
            if self.is(Kind::Equal) {
                self.initializer()?;
            }
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::Capture, capture);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::CaptureList, list);
        self.expect(Kind::RightSquare)?;
        self.finish(Node::CaptureClause, clause);
        Ok(())
    }

    fn shorthand_parameters(&mut self) -> Parsed {
        let mark = self.mark();
        loop {
            let parameter = self.mark();
            if !self.is_any(&[Kind::Identifier, Kind::Wildcard]) {
                return self.unexpected();
            }
            self.eat();
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::ShorthandParameter, parameter);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::ShorthandParameterList, mark);
        Ok(())
    }

    fn closure_parameters(&mut self) -> Parsed {
        let mark = self.mark();
        self.eat();
        let list = self.mark();
        while !self.is(Kind::RightParen) {
            let parameter = self.mark();
            self.attributes()?;
            self.parameter_modifiers(true)?;
            if !self.is_argument_label() {
                return self.unexpected();
            }
            self.eat_as(Kind::Identifier);
            if self.is_argument_label() {
                self.eat_as(Kind::Identifier);
            }
            if self.take(Kind::Colon) {
                self.ty()?;
            }
            self.take_ellipsis();
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::Parameter, parameter);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::ParameterList, list);
        self.expect(Kind::RightParen)?;
        self.finish(Node::ClosureParameterClause, mark);
        Ok(())
    }
}
