use super::{Node, Parsed, Parser};
use crate::swift::token::Kind;

impl Parser<'_> {
    pub(super) fn effects(&mut self) -> Parsed {
        let mark = self.mark();
        if matches!(self.word(), "async" | "reasync") {
            self.eat();
        }
        self.throws_clause()?;
        if self.mark() > mark {
            self.finish(Node::EffectSpecifiers, mark);
        }
        Ok(())
    }

    pub(super) fn throws_clause(&mut self) -> Parsed {
        let mark = self.mark();
        if matches!(self.word(), "throws" | "rethrows") {
            self.eat();
            if self.take(Kind::LeftParen) {
                self.ty()?;
                self.expect(Kind::RightParen)?;
            }
            self.finish(Node::ThrowsClause, mark);
        }
        Ok(())
    }

    pub(super) fn signature(&mut self) -> Parsed {
        let mark = self.mark();
        self.parameters()?;
        self.effects()?;
        if self.is(Kind::Arrow) {
            self.return_clause(true)?;
        }
        self.finish(Node::Signature, mark);
        Ok(())
    }

    pub(super) fn parameter_modifiers(&mut self, is_closure: bool) -> Parsed {
        let mark = self.mark();
        while matches!(self.word(), "_const" | "isolated")
            && !self.starts_parameter_name(is_closure)
        {
            let modifier = self.mark();
            self.eat();
            self.finish(Node::Modifier, modifier);
        }
        self.finish(Node::ModifierList, mark);
        Ok(())
    }

    pub(super) fn parameters(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::LeftParen)?;
        let list = self.mark();
        while !self.is(Kind::RightParen) {
            let parameter = self.mark();
            self.attributes()?;
            self.parameter_modifiers(false)?;
            if !self.is_argument_label() {
                return self.unexpected();
            }
            self.eat_as(Kind::Identifier);
            if self.is_argument_label() {
                self.eat_as(Kind::Identifier);
            }
            self.expect(Kind::Colon)?;
            self.ty()?;
            self.take_ellipsis();
            if self.is(Kind::Equal) {
                self.initializer()?;
            }
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::Parameter, parameter);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::ParameterList, list);
        self.expect(Kind::RightParen)?;
        self.finish(Node::ParameterClause, mark);
        Ok(())
    }

    pub(super) fn enum_parameters(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::LeftParen)?;
        let list = self.mark();
        while !self.is(Kind::RightParen) {
            let parameter = self.mark();
            self.empty(Node::AttributeList);
            self.parameter_modifiers(false)?;
            if self.starts_parameter_name(false) {
                self.eat_as(Kind::Identifier);
                if self.is_argument_label() {
                    self.eat_as(Kind::Identifier);
                }
                self.expect(Kind::Colon)?;
            }
            self.ty()?;
            if self.is(Kind::Equal) {
                self.initializer()?;
            }
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::Parameter, parameter);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::EnumParameterList, list);
        self.expect(Kind::RightParen)?;
        self.finish(Node::EnumParameterClause, mark);
        Ok(())
    }

    pub(super) fn generic_parameters_if_present(&mut self) -> Parsed {
        if self.has_prefix("<") {
            self.generic_parameters()?;
        }
        Ok(())
    }

    pub(super) fn generic_parameters(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect_angle("<")?;
        let list = self.mark();
        while !self.has_prefix(">") && !self.is_word("where") {
            let parameter = self.mark();
            self.attributes()?;
            if (self.is_word("each") || self.is_word("let")) && self.peek_is(Kind::Identifier) {
                self.eat();
            }
            self.expect(Kind::Identifier)?;
            self.take_ellipsis();
            if self.take(Kind::Colon) {
                self.class_or_type()?;
            }
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::GenericParameter, parameter);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::GenericParameterList, list);
        self.where_clause()?;
        self.expect_angle(">")?;
        self.finish(Node::GenericParameterClause, mark);
        Ok(())
    }

    fn class_or_type(&mut self) -> Parsed {
        let mark = self.mark();
        if self.take_word("class") {
            self.finish(Node::IdentifierType, mark);
            return Ok(());
        }
        self.ty()
    }

    /// Reads a `where` that constrains types, if there is one.
    pub(super) fn where_clause(&mut self) -> Parsed {
        let mark = self.mark();
        if !self.take_word("where") {
            return Ok(());
        }
        let list = self.mark();
        loop {
            let requirement = self.mark();
            self.generic_argument_value()?;
            if self.take(Kind::Colon) {
                self.ty()?;
                self.finish(Node::ConformanceRequirement, requirement);
            } else if self.take_operator("==") {
                self.generic_argument_value()?;
                self.finish(Node::SameTypeRequirement, requirement);
            } else {
                return self.unexpected();
            }
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::Requirement, requirement);
            if !goes_on || self.is(Kind::LeftBrace) {
                break;
            }
        }
        self.finish(Node::RequirementList, list);
        self.finish(Node::WhereClause, mark);
        Ok(())
    }

    pub(super) fn inheritance(&mut self) -> Parsed {
        let mark = self.mark();
        if !self.take(Kind::Colon) {
            return Ok(());
        }
        let list = self.mark();
        loop {
            let inherited = self.mark();
            self.class_or_type()?;
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::InheritedType, inherited);
            if !goes_on || self.is(Kind::LeftBrace) || self.is_word("where") {
                break;
            }
        }
        self.finish(Node::InheritedTypeList, list);
        self.finish(Node::InheritanceClause, mark);
        Ok(())
    }
}
