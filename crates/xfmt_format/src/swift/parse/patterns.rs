use super::{Flavor, Matching, Node, Parsed, Parser};
use crate::swift::token::Kind;

impl Parser<'_> {
    /// Reads what `let` or `for` binds.
    pub(super) fn pattern(&mut self) -> Parsed {
        let mark = self.mark();
        match self.current.kind {
            Kind::LeftParen => {
                self.eat();
                self.tuple_pattern()?;
                self.expect(Kind::RightParen)?;
                self.finish(Node::TuplePattern, mark);
            }
            Kind::Wildcard => {
                self.eat();
                self.finish(Node::WildcardPattern, mark);
            }
            _ if self.starts_binding() => {
                self.eat();
                self.nested(Self::pattern)?;
                self.finish(Node::ValueBindingPattern, mark);
            }
            Kind::Identifier => {
                self.eat();
                self.finish(Node::IdentifierPattern, mark);
            }
            _ => return self.unexpected(),
        }
        Ok(())
    }

    fn tuple_pattern(&mut self) -> Parsed {
        let mark = self.mark();
        while !self.is(Kind::RightParen) {
            let element = self.mark();
            if self.is(Kind::Identifier) && self.peek_is(Kind::Colon) {
                self.eat();
                self.eat();
            }
            self.nested(Self::pattern)?;
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::TuplePatternElement, element);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::TuplePatternList, mark);
        Ok(())
    }

    /// Reads a pattern that a value is compared with, as after `case`.
    pub(super) fn matching_pattern(&mut self, context: Matching) -> Parsed {
        let mark = self.mark();
        if self.take_word("is") {
            self.ty()?;
            self.finish(Node::IsPattern, mark);
            return Ok(());
        }
        if self.starts_binding() {
            self.eat();
            self.nested(|parser| parser.matching_pattern(Matching::Bind))?;
            self.finish(Node::ValueBindingPattern, mark);
            return Ok(());
        }
        self.matching(context, |parser| parser.sequence(Flavor::Condition))?;
        if self.is_top(Node::PatternExpr) {
            let inner = self
                .stack
                .pop()
                .and_then(|child| child.as_node())
                .and_then(|node| self.tree.children(node).first().copied());
            self.stack.extend(inner);
        } else {
            self.finish(Node::ExpressionPattern, mark);
        }
        Ok(())
    }

    pub(super) fn type_annotation(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::Colon)?;
        let result = self.mark();
        if self.has_prefix("<") {
            self.generic_parameters()?;
            self.ty()?;
            self.finish(Node::NamedOpaqueType, result);
        } else {
            self.ty()?;
        }
        self.finish(Node::TypeAnnotation, mark);
        Ok(())
    }
}
