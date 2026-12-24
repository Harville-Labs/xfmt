//! Looks ahead to tell types from expressions.

use super::cursor::{Cursor, MAX_LOOK_DEPTH};
use crate::swift::token::Kind;

impl Cursor<'_> {
    pub fn can_parse_type(&mut self) -> bool {
        if self.is_word("repeat") {
            self.advance();
        }
        if !self.can_parse_scalar_type() {
            return false;
        }
        if self.has_prefix("...") {
            self.advance();
        }
        true
    }

    fn can_parse_scalar_type(&mut self) -> bool {
        if self.depth >= MAX_LOOK_DEPTH {
            return false;
        }
        self.depth += 1;
        let can = self.can_parse_scalar_type_inside();
        self.depth -= 1;
        can
    }

    fn can_parse_scalar_type_inside(&mut self) -> bool {
        while self.can_have_specifier() {
            if self.is_simple_specifier() {
                self.advance();
            } else if self.is_word("nonisolated") {
                if !self.can_parse_nonisolated_specifier() {
                    return false;
                }
                self.advance();
                if self.is_inline(Kind::LeftParen) {
                    self.skip_single();
                }
            } else {
                break;
            }
        }
        self.skip_attributes();
        if !self.can_parse_composition() {
            return false;
        }
        if self.can_parse_function_arrow() {
            return self.can_parse_type();
        }
        true
    }

    pub fn can_parse_composition(&mut self) -> bool {
        if matches!(self.word(), "some" | "any" | "each") {
            self.advance();
        }
        loop {
            if !self.can_parse_simple_type() {
                return false;
            }
            if !self.is_operator("&") {
                return true;
            }
            self.advance();
        }
    }

    pub fn can_parse_simple_type(&mut self) -> bool {
        if self.is(Kind::PrefixOperator) && self.text() == "~" {
            self.advance();
        }
        match self.current.kind {
            Kind::Wildcard => self.advance(),
            Kind::LeftParen => {
                self.advance();
                if !self.can_parse_tuple_body() {
                    return false;
                }
            }
            Kind::LeftSquare => {
                self.advance();
                if !self.can_parse_collection_body() {
                    return false;
                }
            }
            Kind::Identifier | Kind::Keyword => match self.text() {
                "repeat" => return true,
                "Any" => self.advance(),
                _ if !self.can_parse_type_identifier(false) => return false,
                _ => {}
            },
            _ => return false,
        }
        loop {
            if self.is(Kind::Period) {
                self.advance();
                if matches!(self.word(), "Type" | "Protocol") {
                    self.advance();
                } else if !self.can_parse_type_identifier(true) {
                    return false;
                }
            } else if self.is_inline(Kind::PostfixQuestion) || self.is_inline(Kind::Exclamation) {
                self.advance();
            } else {
                return true;
            }
        }
    }

    /// Whether what follows `[` is a size and `of`, as in `[3 of Int]`.
    pub fn starts_inline_array(&self) -> bool {
        let mut look = *self;
        (look.can_parse_scalar_type() || look.eat_integer())
            && look.is_word("of")
            && !look.current.starts_line
    }

    fn eat_integer(&mut self) -> bool {
        if self.text() == "-" && self.peek_is(Kind::Integer) {
            self.advance();
        }
        self.eat_ahead(Kind::Integer)
    }

    fn can_parse_collection_body(&mut self) -> bool {
        if self.is_word("repeat") {
            self.advance();
        }
        if self.eat_integer() {
            if !self.is_word("of") {
                return false;
            }
        } else if !self.can_parse_scalar_type() {
            return false;
        }
        if self.is_word("of") && !self.current.starts_line {
            self.advance();
            return self.can_parse_generic_argument() && self.eat_ahead(Kind::RightSquare);
        }
        if self.has_prefix("...") {
            self.advance();
        }
        if self.eat_ahead(Kind::Colon) && !self.can_parse_type() {
            return false;
        }
        self.eat_ahead(Kind::RightSquare)
    }

    fn can_parse_tuple_body(&mut self) -> bool {
        if self.is_any(&[Kind::RightParen, Kind::RightBrace])
            || self.has_prefix("...")
            || (!self.is_word("inout") && self.starts_declaration(false))
        {
            return self.eat_ahead(Kind::RightParen);
        }
        loop {
            if self.is_word("inout") {
                self.advance();
            }
            if self.starts_parameter_name(false) {
                self.advance();
                if self.is_argument_label() {
                    self.advance();
                }
                if !self.eat_ahead(Kind::Colon) || !self.can_parse_type() {
                    return false;
                }
                if self.eat_ahead(Kind::Equal) {
                    while !self.is_any(&[
                        Kind::Eof,
                        Kind::RightParen,
                        Kind::RightBrace,
                        Kind::Comma,
                    ]) {
                        self.skip_single();
                    }
                }
            } else if !self.can_parse_type() {
                return false;
            }
            if self.has_prefix("...") {
                self.advance();
            }
            if !self.eat_ahead(Kind::Comma) || self.is(Kind::RightParen) {
                return self.eat_ahead(Kind::RightParen);
            }
        }
    }

    pub fn can_parse_function_arrow(&mut self) -> bool {
        let before = *self;
        self.skip_effects();
        if self.eat_ahead(Kind::Arrow) {
            return true;
        }
        *self = before;
        false
    }

    pub fn skip_effects(&mut self) {
        loop {
            match self.word() {
                "async" | "reasync" => self.advance(),
                "throws" | "rethrows" => {
                    self.advance();
                    if self.is(Kind::LeftParen) {
                        self.skip_single();
                    }
                }
                _ => return,
            }
        }
    }

    fn can_parse_type_identifier(&mut self, allows_keyword: bool) -> bool {
        self.skip_module_selector();
        match self.current.kind {
            Kind::Identifier => {}
            Kind::Keyword if allows_keyword || matches!(self.text(), "Self" | "Any") => {}
            _ => return false,
        }
        self.advance();
        !self.has_prefix("<") || self.skip_generic_arguments()
    }

    pub fn is_generic_argument_list(&self) -> bool {
        if !self.has_prefix("<") || self.has_prefix("<>") {
            return false;
        }
        let mut look = *self;
        look.skip_generic_arguments()
            && match look.current.kind {
                Kind::RightParen
                | Kind::RightSquare
                | Kind::LeftBrace
                | Kind::RightBrace
                | Kind::Period
                | Kind::Comma
                | Kind::Semicolon
                | Kind::Eof
                | Kind::Exclamation
                | Kind::PostfixQuestion
                | Kind::Colon => true,
                Kind::BinaryOperator => look.text() == "&",
                Kind::LeftParen | Kind::LeftSquare => !look.current.starts_line,
                _ => false,
            }
    }

    fn can_parse_generic_argument(&mut self) -> bool {
        self.eat_integer() || self.can_parse_type()
    }

    fn skip_generic_arguments(&mut self) -> bool {
        self.advance_prefix(1);
        while !self.has_prefix(">") {
            if !self.can_parse_generic_argument() {
                return false;
            }
            if !self.eat_ahead(Kind::Comma) {
                break;
            }
        }
        let closes = self.has_prefix(">");
        if closes {
            self.advance_prefix(1);
        }
        closes
    }
}
