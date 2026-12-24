use super::{Flavor, Node, Parsed, Parser, statements::Content};
use crate::swift::token::Kind;

impl Parser<'_> {
    /// Reads the calls and members after the operand that starts at the mark.
    pub(super) fn postfix(&mut self, mark: usize, flavor: Flavor) -> Parsed {
        loop {
            if flavor == Flavor::Directive && self.current.starts_line {
                return Ok(());
            }
            match self.current.kind {
                Kind::Period => self.member(mark)?,
                Kind::LeftParen | Kind::LeftSquare if !self.current.starts_line => {
                    self.call(mark, flavor)?;
                }
                Kind::LeftBrace if !self.is_literal() && self.is_trailing_closure(flavor) => {
                    self.empty(Node::ArgumentList);
                    self.closures()?;
                    self.finish(Node::Call, mark);
                    if self.is(Kind::LeftBrace) {
                        return Ok(());
                    }
                }
                Kind::PostfixQuestion => {
                    self.eat();
                    self.finish(Node::OptionalChaining, mark);
                }
                Kind::Exclamation => {
                    self.eat();
                    self.finish(Node::ForceUnwrap, mark);
                }
                Kind::PostfixOperator => {
                    self.eat();
                    self.finish(Node::PostfixOperator, mark);
                }
                Kind::PoundIf if self.starts_postfix_condition() => {
                    self.conditional(Content::Postfix)?;
                    self.finish(Node::PostfixIfConfig, mark);
                }
                _ => return Ok(()),
            }
        }
    }

    fn is_literal(&self) -> bool {
        [
            Node::Literal,
            Node::StringLiteral,
            Node::Array,
            Node::Dictionary,
        ]
        .iter()
        .any(|kind| self.is_top(*kind))
    }

    fn call(&mut self, mark: usize, flavor: Flavor) -> Parsed {
        let (close, kind) = if self.is(Kind::LeftParen) {
            (Kind::RightParen, Node::Call)
        } else {
            (Kind::RightSquare, Node::SubscriptCall)
        };
        let inside = if flavor == Flavor::Attribute && kind == Node::Call {
            Flavor::Attribute
        } else {
            Flavor::Basic
        };
        self.eat();
        self.arguments(inside)?;
        self.expect(close)?;
        self.trailing_closures(flavor)?;
        self.finish(kind, mark);
        Ok(())
    }

    /// Reads the part of a chain that a branch of an `#if` holds.
    pub(super) fn conditional_postfix(&mut self) -> Parsed {
        let mark = self.mark();
        if self.is(Kind::Period) {
            self.member(mark)?;
        } else if self.is(Kind::PoundIf) {
            self.conditional(Content::Postfix)?;
            self.finish(Node::PostfixIfConfig, mark);
        } else {
            return Ok(());
        }
        self.postfix(mark, Flavor::Basic)
    }
}
