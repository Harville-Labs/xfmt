use super::{Flavor, Matching, Node, Parsed, Parser};
use crate::swift::token::Kind;

/// What the branches of an `#if` hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Content {
    Attributes,
    Statements,
    Members,
    SwitchCases,
    Postfix,
}

impl Parser<'_> {
    pub(super) fn file(&mut self) -> Parsed {
        self.take(Kind::Shebang);
        self.statements(false)?;
        self.expect(Kind::Eof)?;
        self.finish(Node::File, 0);
        Ok(())
    }

    /// Reads statements up to the end of a block, or up to the next case of a switch.
    pub(super) fn statements(&mut self, is_in_case: bool) -> Parsed {
        let mark = self.mark();
        let mut needs_line = false;
        loop {
            if self.is_any(&[Kind::RightBrace, Kind::Eof]) || self.current.kind.is_clause_end() {
                break;
            }
            if is_in_case
                && (matches!(self.word(), "case" | "default")
                    || self.starts_conditional_switch_cases())
            {
                break;
            }
            if needs_line && !self.current.starts_line {
                return self.unexpected();
            }
            let item = self.mark();
            let takes_semicolon = self.statement_item()?;
            needs_line = !(takes_semicolon && self.take(Kind::Semicolon));
            self.finish(Node::CodeBlockItem, item);
        }
        self.finish(Node::CodeBlockItemList, mark);
        Ok(())
    }

    fn statement_item(&mut self) -> Parsed<bool> {
        if self.is(Kind::PoundIf) && !self.starts_attribute() {
            self.conditional(Content::Statements)?;
            return Ok(false);
        }
        if self.is(Kind::PoundSourceLocation) {
            self.source_location()?;
            return Ok(false);
        }
        if self.starts_declaration(false) {
            self.nested(|parser| parser.declaration(false))?;
        } else if self.starts_statement(false) {
            self.nested(Self::statement)?;
        } else {
            self.plain_expression(Flavor::Basic)?;
        }
        Ok(true)
    }

    pub(super) fn source_location(&mut self) -> Parsed {
        let mark = self.mark();
        self.eat();
        self.expect(Kind::LeftParen)?;
        while !self.is(Kind::RightParen) {
            if self.is_any(&[Kind::Eof, Kind::LeftParen]) {
                return self.unexpected();
            }
            self.eat();
        }
        self.eat();
        self.finish(Node::SourceLocation, mark);
        Ok(())
    }

    pub(super) fn block(&mut self) -> Parsed {
        self.matching(Matching::None, |parser| {
            let mark = parser.mark();
            parser.expect(Kind::LeftBrace)?;
            parser.statements(false)?;
            parser.expect(Kind::RightBrace)?;
            parser.finish(Node::CodeBlock, mark);
            Ok(())
        })
    }

    pub(super) fn conditional(&mut self, content: Content) -> Parsed {
        self.nested(|parser| parser.conditional_inside(content))
    }

    fn conditional_inside(&mut self, content: Content) -> Parsed {
        let mark = self.mark();
        loop {
            let clause = self.mark();
            let has_condition = !self.is(Kind::PoundElse);
            self.eat();
            if has_condition {
                self.matching(Matching::None, |parser| parser.sequence(Flavor::Directive))?;
            } else if self.is_word("if") && !self.current.starts_line {
                return self.unexpected();
            }
            match content {
                Content::Attributes => self.attributes()?,
                Content::Statements => self.statements(false)?,
                Content::Members => self.members()?,
                Content::SwitchCases => self.switch_cases()?,
                Content::Postfix => self.conditional_postfix()?,
            }
            self.finish(Node::IfConfigClause, clause);
            if !self.is_any(&[Kind::PoundElseif, Kind::PoundElse]) {
                break;
            }
        }
        self.expect(Kind::PoundEndif)?;
        self.finish(Node::IfConfigDecl, mark);
        Ok(())
    }

    fn statement(&mut self) -> Parsed {
        let mark = self.mark();
        if self.is(Kind::Identifier) && self.peek_is(Kind::Colon) {
            self.eat();
            self.eat();
            self.unlabeled_statement()?;
            self.finish(Node::LabeledStmt, mark);
            return Ok(());
        }
        self.unlabeled_statement()
    }

    fn unlabeled_statement(&mut self) -> Parsed {
        let mark = self.mark();
        let kind = match self.word() {
            "if" => {
                self.if_expression()?;
                Node::ExpressionStmt
            }
            "switch" => {
                self.switch_expression()?;
                Node::ExpressionStmt
            }
            "guard" => {
                self.eat();
                self.conditions()?;
                self.expect_word("else")?;
                self.block()?;
                Node::GuardStmt
            }
            "for" => return self.for_statement(),
            "while" => {
                self.eat();
                self.conditions()?;
                self.block()?;
                Node::WhileStmt
            }
            "repeat" => {
                self.eat();
                self.block()?;
                self.expect_word("while")?;
                self.plain_expression(Flavor::Basic)?;
                Node::RepeatStmt
            }
            "do" => return self.do_statement(),
            "defer" => {
                self.eat();
                self.block()?;
                Node::DeferStmt
            }
            word @ ("break" | "continue") => {
                let kind = if word == "break" {
                    Node::BreakStmt
                } else {
                    Node::ContinueStmt
                };
                self.eat();
                if self.is_inline(Kind::Identifier)
                    && !self.starts_statement(true)
                    && !self.starts_declaration(false)
                {
                    self.eat();
                }
                kind
            }
            "fallthrough" => {
                self.eat();
                Node::FallthroughStmt
            }
            "return" => {
                self.eat();
                if self.starts_returned_value() {
                    self.plain_expression(Flavor::Basic)?;
                }
                Node::ReturnStmt
            }
            "throw" => {
                self.eat();
                self.plain_expression(Flavor::Basic)?;
                Node::ThrowStmt
            }
            "discard" => {
                self.eat();
                self.plain_expression(Flavor::Basic)?;
                Node::DiscardStmt
            }
            "yield" => {
                self.eat();
                self.plain_expression(Flavor::Basic)?;
                Node::YieldStmt
            }
            _ => return self.unexpected(),
        };
        self.finish(kind, mark);
        Ok(())
    }

    fn starts_returned_value(&self) -> bool {
        let ends = self.is_any(&[Kind::RightBrace, Kind::Semicolon, Kind::PoundIf, Kind::Eof])
            || self.current.kind.is_clause_end()
            || matches!(self.word(), "case" | "default");
        if ends {
            return false;
        }
        if matches!(self.word(), "if" | "switch") {
            return true;
        }
        !self.starts_statement(true)
            && !self.starts_declaration(false)
            && !(self.current.starts_line && self.starts_switch_case())
    }

    fn for_statement(&mut self) -> Parsed {
        let mark = self.mark();
        self.eat();
        self.take_word("try");
        self.take_word("await");
        if self.is_word("unsafe") && !self.after().is_word("in") && !self.peek_is(Kind::Colon) {
            self.eat();
        }
        if self.take_word("case") {
            self.matching_pattern(Matching::Match)?;
        } else {
            self.pattern()?;
        }
        if self.is(Kind::Colon) {
            self.type_annotation()?;
        }
        self.expect_word("in")?;
        self.plain_expression(Flavor::Condition)?;
        self.guard_where(Flavor::Condition)?;
        self.block()?;
        self.finish(Node::ForStmt, mark);
        Ok(())
    }

    fn guard_where(&mut self, flavor: Flavor) -> Parsed {
        let mark = self.mark();
        if self.take_word("where") {
            self.plain_expression(flavor)?;
            self.finish(Node::GuardWhere, mark);
        }
        Ok(())
    }

    fn do_statement(&mut self) -> Parsed {
        let mark = self.mark();
        self.eat();
        self.throws_clause()?;
        self.block()?;
        while self.is_word("catch") {
            let clause = self.mark();
            self.eat();
            while !self.is(Kind::LeftBrace) {
                let item = self.mark();
                if !self.is_word("where") {
                    self.matching_pattern(Matching::Match)?;
                }
                self.guard_where(Flavor::Condition)?;
                let goes_on = self.take(Kind::Comma);
                self.finish(Node::CatchItem, item);
                if !goes_on {
                    break;
                }
            }
            self.block()?;
            self.finish(Node::CatchClause, clause);
        }
        self.finish(Node::DoStmt, mark);
        Ok(())
    }

    pub(super) fn if_expression(&mut self) -> Parsed {
        self.nested(|parser| {
            let mark = parser.mark();
            parser.eat();
            parser.conditions()?;
            parser.block()?;
            if parser.take_word("else") {
                if parser.is_word("if") {
                    parser.if_expression()?;
                } else {
                    parser.block()?;
                }
            }
            parser.finish(Node::IfExpr, mark);
            Ok(())
        })
    }

    fn conditions(&mut self) -> Parsed {
        self.matching(Matching::None, |parser| {
            let mark = parser.mark();
            loop {
                let condition = parser.mark();
                parser.condition()?;
                let goes_on = parser.take(Kind::Comma);
                parser.finish(Node::Condition, condition);
                if !goes_on {
                    break;
                }
            }
            parser.finish(Node::ConditionList, mark);
            Ok(())
        })
    }

    pub(super) fn available_condition(&mut self) -> Parsed {
        let mark = self.mark();
        self.eat();
        self.expect(Kind::LeftParen)?;
        self.availability()?;
        self.expect(Kind::RightParen)?;
        self.finish(Node::AvailabilityCondition, mark);
        Ok(())
    }

    fn condition(&mut self) -> Parsed {
        let mark = self.mark();
        let kind = match self.word() {
            "case" => {
                self.eat();
                self.matching_pattern(Matching::Match)?;
                Node::MatchingCondition
            }
            "let" | "var" | "inout" => {
                self.eat();
                self.matching_pattern(Matching::Bind)?;
                Node::BindingCondition
            }
            _ if self.is_any(&[Kind::PoundAvailable, Kind::PoundUnavailable]) => {
                return self.available_condition();
            }
            _ => return self.expression(Flavor::Condition),
        };
        if self.is(Kind::Colon) {
            self.type_annotation()?;
        }
        let initializer = self.mark();
        if self.take(Kind::Equal) {
            self.expression(Flavor::Condition)?;
            self.finish(Node::InitializerClause, initializer);
        }
        self.finish(kind, mark);
        Ok(())
    }

    pub(super) fn switch_expression(&mut self) -> Parsed {
        let mark = self.mark();
        self.eat();
        self.plain_expression(Flavor::Condition)?;
        self.expect(Kind::LeftBrace)?;
        self.matching(Matching::None, |parser| parser.nested(Self::switch_cases))?;
        self.expect(Kind::RightBrace)?;
        self.finish(Node::SwitchExpr, mark);
        Ok(())
    }

    fn switch_cases(&mut self) -> Parsed {
        let mark = self.mark();
        while !self.is(Kind::RightBrace) && !self.current.kind.is_clause_end() {
            if self.is(Kind::PoundIf) {
                self.conditional(Content::SwitchCases)?;
            } else {
                self.switch_case()?;
            }
        }
        self.finish(Node::SwitchCaseList, mark);
        Ok(())
    }

    fn switch_case(&mut self) -> Parsed {
        let mark = self.mark();
        if self.is(Kind::At) {
            self.type_attribute()?;
        }
        let label = self.mark();
        if self.take_word("default") {
            self.expect(Kind::Colon)?;
            self.finish(Node::DefaultLabel, label);
        } else {
            self.expect_word("case")?;
            let list = self.mark();
            loop {
                let item = self.mark();
                self.matching_pattern(Matching::Match)?;
                self.guard_where(Flavor::Basic)?;
                let goes_on = self.take(Kind::Comma);
                self.finish(Node::CaseItem, item);
                if !goes_on {
                    break;
                }
            }
            self.finish(Node::CaseItemList, list);
            self.expect(Kind::Colon)?;
            self.finish(Node::CaseLabel, label);
        }
        self.statements(true)?;
        self.finish(Node::SwitchCase, mark);
        Ok(())
    }
}
