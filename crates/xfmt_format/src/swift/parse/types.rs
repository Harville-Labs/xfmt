use super::{super::token::Kind, Node, Parsed, Parser};

impl Parser<'_> {
    pub(super) fn ty(&mut self) -> Parsed {
        let mark = self.mark();
        if self.take_word("repeat") {
            self.scalar_type()?;
            self.finish(Node::PackExpansionType, mark);
            return Ok(());
        }
        self.scalar_type()
    }

    fn scalar_type(&mut self) -> Parsed {
        self.nested(Self::scalar_type_inside)
    }

    fn scalar_type_inside(&mut self) -> Parsed {
        let mark = self.mark();
        let has_prefix = self.type_prefix()?;
        let base = self.mark();
        self.composition_type()?;
        if { self.at }.can_parse_function_arrow() {
            self.effects()?;
            self.return_clause(false)?;
            self.finish(Node::FunctionType, base);
        }
        if has_prefix {
            self.finish(Node::AttributedType, mark);
        }
        Ok(())
    }

    fn type_prefix(&mut self) -> Parsed<bool> {
        let start = self.tree.tokens.len();
        self.type_specifiers()?;
        self.type_attributes()?;
        let late = self.mark();
        if self.is_word("nonisolated") && self.can_have_specifier() {
            self.nonisolated_specifier()?;
        }
        self.finish(Node::SpecifierList, late);
        if self.tree.tokens.len() == start {
            self.stack.truncate(self.stack.len() - 3);
            return Ok(false);
        }
        Ok(true)
    }

    fn type_specifiers(&mut self) -> Parsed {
        let mark = self.mark();
        while self.can_have_specifier() {
            if self.is_simple_specifier() {
                let specifier = self.mark();
                self.eat();
                self.finish(Node::Specifier, specifier);
            } else if self.is_word("nonisolated") {
                self.nonisolated_specifier()?;
            } else {
                break;
            }
        }
        self.finish(Node::SpecifierList, mark);
        Ok(())
    }

    fn nonisolated_specifier(&mut self) -> Parsed {
        let mark = self.mark();
        self.eat();
        if self.is_inline(Kind::LeftParen) && self.peek_word("nonsending") {
            self.eat();
            self.eat();
            self.expect(Kind::RightParen)?;
        }
        self.finish(Node::Specifier, mark);
        Ok(())
    }

    fn peek_word(&self, word: &str) -> bool {
        self.after().is_word(word)
    }

    fn type_attributes(&mut self) -> Parsed {
        let mark = self.mark();
        while self.is(Kind::At) {
            self.type_attribute()?;
        }
        self.finish(Node::AttributeList, mark);
        Ok(())
    }

    fn composition_type(&mut self) -> Parsed {
        let mark = self.mark();
        if self.take_word("each") {
            self.simple_type()?;
            self.finish(Node::PackElementType, mark);
            return Ok(());
        }
        let is_constrained = self.take_word("some") || self.take_word("any");
        let base = self.mark();
        self.simple_type()?;
        if self.is_operator("&") {
            self.eat();
            self.finish(Node::CompositionElement, base);
            loop {
                let element = self.mark();
                self.simple_type()?;
                let goes_on = self.take_operator("&");
                self.finish(Node::CompositionElement, element);
                if !goes_on {
                    break;
                }
            }
            self.finish(Node::CompositionType, base);
        }
        if is_constrained {
            self.finish(Node::SomeOrAnyType, mark);
        }
        Ok(())
    }

    pub(super) fn simple_type(&mut self) -> Parsed {
        self.simple_type_with(true, false)
    }

    pub(super) fn attribute_name(&mut self) -> Parsed {
        self.simple_type_with(true, true)
    }

    /// Reads the type that starts an expression, whose members the expression takes.
    pub(super) fn type_without_members(&mut self) -> Parsed {
        self.simple_type_with(false, false)
    }

    fn simple_type_with(&mut self, has_members: bool, is_attribute: bool) -> Parsed {
        let mark = self.mark();
        let is_suppressed = self.is(Kind::PrefixOperator) && self.text() == "~";
        if is_suppressed {
            self.eat();
        }
        let base = self.mark();
        match self.current.kind {
            _ if self.is_module_selector() => self.identifier_type()?,
            Kind::Identifier => self.identifier_type()?,
            Kind::Keyword if matches!(self.text(), "Self" | "Any") => self.identifier_type()?,
            Kind::LeftParen => self.tuple_type()?,
            Kind::LeftSquare => self.collection_type()?,
            Kind::Wildcard => {
                self.eat();
                self.finish(Node::IdentifierType, base);
            }
            _ => return self.unexpected(),
        }
        loop {
            let is_metatype = matches!(self.after().word(), "Type" | "Protocol");
            if self.is(Kind::Period) && (has_members || is_metatype) {
                self.eat();
                if is_metatype {
                    self.eat();
                    self.finish(Node::MetatypeType, base);
                    continue;
                }
                self.module_selector();
                if !matches!(self.current.kind, Kind::Identifier | Kind::Keyword) {
                    return self.unexpected();
                }
                self.eat_as(Kind::Identifier);
                self.generic_arguments_if_present()?;
                self.finish(Node::MemberType, base);
            } else if !is_attribute
                && (self.is_inline(Kind::PostfixQuestion) || self.is_inline(Kind::Exclamation))
            {
                self.eat();
                self.finish(Node::OptionalType, base);
            } else {
                break;
            }
        }
        if is_suppressed {
            self.finish(Node::SuppressedType, mark);
        }
        Ok(())
    }

    pub(super) fn module_selector(&mut self) {
        while self.is_module_selector() {
            self.eat_as(Kind::Identifier);
            self.eat();
        }
    }

    fn identifier_type(&mut self) -> Parsed {
        let mark = self.mark();
        self.module_selector();
        if !matches!(self.current.kind, Kind::Identifier | Kind::Keyword) {
            return self.unexpected();
        }
        self.eat();
        self.generic_arguments_if_present()?;
        self.finish(Node::IdentifierType, mark);
        Ok(())
    }

    fn generic_arguments_if_present(&mut self) -> Parsed {
        if self.has_prefix("<") {
            self.generic_arguments()?;
        }
        Ok(())
    }

    pub(super) fn generic_arguments(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect_angle("<")?;
        while !self.has_prefix(">") {
            let argument = self.mark();
            self.generic_argument_value()?;
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::GenericArgument, argument);
            if !goes_on {
                break;
            }
        }
        self.expect_angle(">")?;
        self.finish(Node::GenericArgumentClause, mark);
        Ok(())
    }

    pub(super) fn generic_argument_value(&mut self) -> Parsed {
        let mark = self.mark();
        if self.text() == "-" && self.peek_is(Kind::Integer) {
            self.eat();
            let literal = self.mark();
            self.eat();
            self.finish(Node::Literal, literal);
            self.finish(Node::PrefixOperator, mark);
            Ok(())
        } else if self.take(Kind::Integer) {
            self.finish(Node::Literal, mark);
            Ok(())
        } else {
            self.ty()
        }
    }

    fn tuple_type(&mut self) -> Parsed {
        let mark = self.mark();
        self.eat();
        let list = self.mark();
        while !self.is(Kind::RightParen) {
            let element = self.mark();
            if self.is_word("inout") {
                let mut look = self.at;
                look.advance();
                if look.starts_parameter_name(false) {
                    self.eat();
                }
            }
            if self.starts_parameter_name(false) {
                self.eat_as(Kind::Identifier);
                if self.is_argument_label() {
                    self.eat_as(Kind::Identifier);
                }
                self.expect(Kind::Colon)?;
            }
            self.ty()?;
            self.take_ellipsis();
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::TupleTypeElement, element);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::TupleTypeList, list);
        self.expect(Kind::RightParen)?;
        self.finish(Node::TupleType, mark);
        Ok(())
    }

    fn collection_type(&mut self) -> Parsed {
        let mark = self.mark();
        self.eat();
        if self.starts_inline_array() {
            let count = self.mark();
            self.generic_argument_value()?;
            self.finish(Node::GenericArgument, count);
            self.expect_word("of")?;
            let element = self.mark();
            self.generic_argument_value()?;
            self.finish(Node::GenericArgument, element);
            self.expect(Kind::RightSquare)?;
            self.finish(Node::InlineArrayType, mark);
            return Ok(());
        }
        self.ty()?;
        let kind = if self.take(Kind::Colon) {
            self.ty()?;
            Node::DictionaryType
        } else {
            Node::ArrayType
        };
        self.expect(Kind::RightSquare)?;
        self.finish(kind, mark);
        Ok(())
    }

    pub(super) fn return_clause(&mut self, allows_opaque: bool) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::Arrow)?;
        let result = self.mark();
        if allows_opaque && self.has_prefix("<") {
            self.generic_parameters()?;
            self.ty()?;
            self.finish(Node::NamedOpaqueType, result);
        } else {
            self.ty()?;
        }
        self.finish(Node::ReturnClause, mark);
        Ok(())
    }
}
