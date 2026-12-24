use super::{Flavor, Matching, Node, Parsed, Parser};
use crate::swift::token::Kind;

impl Parser<'_> {
    pub(super) fn primary(&mut self, flavor: Flavor) -> Parsed {
        let mark = self.mark();
        if self.is_module_selector() {
            return self.name_expression(flavor);
        }
        match self.current.kind {
            Kind::Integer | Kind::Float | Kind::Regex => self.literal(),
            Kind::String | Kind::MultilineString => return self.string(),
            Kind::Dollar => {
                self.eat();
                self.finish(Node::Reference, mark);
            }
            Kind::Wildcard => {
                self.eat();
                self.finish(Node::Discard, mark);
            }
            Kind::Pound => return self.macro_expansion(flavor),
            Kind::PoundAvailable | Kind::PoundUnavailable => return self.available_condition(),
            Kind::LeftBrace => return self.closure(),
            Kind::LeftParen => {
                self.eat();
                self.arguments(Flavor::Basic)?;
                self.expect(Kind::RightParen)?;
                self.finish(Node::Tuple, mark);
            }
            Kind::LeftSquare => return self.collection(),
            Kind::Period => self.member(mark)?,
            Kind::Identifier => {
                if self.binds_name() {
                    self.eat();
                    self.finish(Node::IdentifierPattern, mark);
                    self.finish(Node::PatternExpr, mark);
                    return Ok(());
                }
                return self.name_expression(flavor);
            }
            Kind::Keyword => match self.text() {
                "nil" | "true" | "false" => self.literal(),
                "self" | "Self" | "init" | "deinit" | "subscript" => {
                    return self.name_expression(flavor);
                }
                "Any" => {
                    self.eat();
                    self.finish(Node::IdentifierType, mark);
                    self.finish(Node::TypeExpr, mark);
                }
                "super" => {
                    self.eat();
                    self.finish(Node::Super, mark);
                }
                _ => return self.unexpected(),
            },
            _ => return self.unexpected(),
        }
        Ok(())
    }

    fn literal(&mut self) {
        let mark = self.mark();
        self.eat();
        self.finish(Node::Literal, mark);
    }

    pub(super) fn string(&mut self) -> Parsed {
        let mark = self.mark();
        if !self.is_any(&[Kind::String, Kind::MultilineString]) {
            return self.unexpected();
        }
        self.eat();
        self.finish(Node::StringLiteral, mark);
        Ok(())
    }

    fn binds_name(&self) -> bool {
        self.pattern == Matching::Bind && {
            let next = self.after();
            if next.is_operator("<") {
                !next.is_generic_argument_list()
            } else {
                !next.is_any(&[Kind::Period, Kind::LeftParen, Kind::LeftSquare])
            }
        }
    }

    fn name_expression(&mut self, flavor: Flavor) -> Parsed {
        let mark = self.mark();
        self.reference(flavor == Flavor::Attribute)?;
        self.specialize(mark)
    }

    fn specialize(&mut self, mark: usize) -> Parsed {
        if self.is_generic_argument_list() {
            self.generic_arguments()?;
            self.finish(Node::GenericSpecialization, mark);
        }
        Ok(())
    }

    fn reference(&mut self, takes_special: bool) -> Parsed {
        let mark = self.mark();
        self.module_selector();
        match (self.current.kind, self.word()) {
            (Kind::Identifier, _) | (_, "init" | "self" | "Self" | "deinit" | "subscript") => {
                self.eat();
            }
            (Kind::Keyword, _) => self.eat_as(Kind::Identifier),
            _ => return self.unexpected(),
        }
        if self.starts_argument_names(takes_special) {
            self.argument_names()?;
        }
        self.finish(Node::Reference, mark);
        Ok(())
    }

    fn argument_names(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::LeftParen)?;
        while !self.is(Kind::RightParen) {
            let name = self.mark();
            self.eat();
            self.expect(Kind::Colon)?;
            self.finish(Node::NameArgument, name);
        }
        self.eat();
        self.finish(Node::NameArguments, mark);
        Ok(())
    }

    /// Reads `.name` after the base that starts at the mark, if there is one.
    pub(super) fn member(&mut self, mark: usize) -> Parsed {
        self.expect(Kind::Period)?;
        if self.is(Kind::Integer) || (self.is_word("self") && !self.is_module_selector()) {
            let name = self.mark();
            self.eat();
            self.finish(Node::Reference, name);
        } else {
            self.reference(false)?;
        }
        self.finish(Node::MemberAccess, mark);
        self.specialize(mark)
    }

    fn macro_expansion(&mut self, flavor: Flavor) -> Parsed {
        let mark = self.mark();
        self.macro_call(flavor)?;
        self.finish(Node::MacroExpansion, mark);
        Ok(())
    }

    pub(super) fn macro_call(&mut self, flavor: Flavor) -> Parsed {
        self.expect(Kind::Pound)?;
        self.module_selector();
        if !self.is_any(&[Kind::Identifier, Kind::Keyword]) {
            return self.unexpected();
        }
        self.eat_as(Kind::Identifier);
        if self.is_generic_argument_list() {
            self.generic_arguments()?;
        }
        if self.is_inline(Kind::LeftParen) {
            self.eat();
            self.arguments(Flavor::Basic)?;
            self.expect(Kind::RightParen)?;
        } else {
            self.empty(Node::ArgumentList);
        }
        self.trailing_closures(flavor)
    }

    pub(super) fn trailing_closures(&mut self, flavor: Flavor) -> Parsed {
        let has_closure =
            flavor == Flavor::Basic && self.is(Kind::LeftBrace) && self.is_trailing_closure(flavor);
        if has_closure {
            self.closures()
        } else {
            self.empty(Node::TrailingClosureList);
            Ok(())
        }
    }

    pub(super) fn closures(&mut self) -> Parsed {
        self.closure()?;
        let mark = self.mark();
        while self.starts_labeled_closure() {
            let labeled = self.mark();
            self.eat_as(Kind::Identifier);
            self.eat();
            self.closure()?;
            self.finish(Node::TrailingClosure, labeled);
        }
        self.finish(Node::TrailingClosureList, mark);
        Ok(())
    }

    fn collection(&mut self) -> Parsed {
        self.matching(Matching::None, Self::collection_inside)
    }

    fn collection_inside(&mut self) -> Parsed {
        let mark = self.mark();
        if self.after().starts_inline_array() {
            self.type_without_members()?;
            self.finish(Node::TypeExpr, mark);
            return Ok(());
        }
        self.eat();
        if self.is(Kind::Colon) && self.peek_is(Kind::RightSquare) {
            self.eat();
            self.eat();
            self.finish(Node::Dictionary, mark);
            return Ok(());
        }
        let list = self.mark();
        let mut is_dictionary = false;
        while !self.is(Kind::RightSquare) {
            let element = self.mark();
            self.expression(Flavor::Basic)?;
            if self.mark() == list + 1 {
                is_dictionary = self.is(Kind::Colon);
            }
            if is_dictionary {
                self.expect(Kind::Colon)?;
                self.expression(Flavor::Basic)?;
            }
            let goes_on = self.take(Kind::Comma);
            let kind = if is_dictionary {
                Node::DictionaryElement
            } else {
                Node::ArrayElement
            };
            self.finish(kind, element);
            if !goes_on {
                break;
            }
        }
        let (list_kind, kind) = if is_dictionary {
            (Node::DictionaryList, Node::Dictionary)
        } else {
            (Node::ArrayList, Node::Array)
        };
        self.finish(list_kind, list);
        self.expect(Kind::RightSquare)?;
        self.finish(kind, mark);
        Ok(())
    }

    pub(super) fn key_path(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::Backslash)?;
        let mut may_follow_type = true;
        if !self.has_prefix(".") {
            self.type_without_members()?;
        }
        loop {
            let component = self.mark();
            let next = self.peek();
            if self.is_inline(Kind::LeftSquare)
                || (may_follow_type && self.is(Kind::Period) && next.kind == Kind::LeftSquare)
            {
                self.take(Kind::Period);
                let subscript = self.mark();
                self.eat();
                self.arguments(Flavor::Basic)?;
                self.expect(Kind::RightSquare)?;
                self.finish(Node::KeyPathSubscript, subscript);
            } else if self.is(Kind::Period) {
                self.eat();
                if self.is(Kind::Integer) || self.is_word("self") {
                    let name = self.mark();
                    self.eat();
                    self.finish(Node::Reference, name);
                } else {
                    self.reference(false)?;
                }
                if self.is_generic_argument_list() {
                    self.generic_arguments()?;
                }
            } else if self.is_optional_component(may_follow_type) {
                if self.has_prefix(".") {
                    self.eat_prefix(1, Kind::Period);
                }
                let kind = if self.has_prefix("!") {
                    Kind::Exclamation
                } else {
                    Kind::PostfixQuestion
                };
                self.eat_prefix(1, kind);
            } else {
                break;
            }
            may_follow_type = false;
            self.finish(Node::KeyPathComponent, component);
        }
        self.finish(Node::KeyPath, mark);
        Ok(())
    }

    fn is_optional_component(&self, may_follow_type: bool) -> bool {
        let is_operator = self.current.kind.is_operator()
            || self.is_any(&[Kind::PostfixQuestion, Kind::Exclamation]);
        let marks = match self.text().strip_prefix('.') {
            Some(marks) if may_follow_type => marks,
            _ => self.text(),
        };
        is_operator && marks.starts_with(['?', '!'])
    }
}
