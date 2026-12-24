use super::{Cursor, Flavor, Matching, Node, Parsed, Parser, fold::fold};
use crate::swift::token::Kind;

pub(super) fn is_binding(word: &str) -> bool {
    matches!(
        word,
        "let" | "var" | "inout" | "_mutating" | "_borrowing" | "_consuming" | "borrowing"
    )
}

impl Cursor<'_> {
    /// Whether `let` or another word that binds names starts a pattern here.
    pub fn starts_binding(&self) -> bool {
        is_binding(self.word())
            && (!self.word().ends_with("borrowing") || {
                let next = self.after();
                !next.current.starts_line && next.is_any(&[Kind::Identifier, Kind::Wildcard])
            })
    }
}

impl Parser<'_> {
    pub(super) fn expression(&mut self, flavor: Flavor) -> Parsed {
        if self.pattern != Matching::None && (self.starts_binding() || self.is_word("is")) {
            let mark = self.mark();
            self.matching_pattern(Matching::Match)?;
            self.finish(Node::PatternExpr, mark);
            return Ok(());
        }
        self.sequence(flavor)
    }

    pub(super) fn plain_expression(&mut self, flavor: Flavor) -> Parsed {
        self.matching(Matching::None, |parser| parser.expression(flavor))
    }

    pub(super) fn sequence(&mut self, flavor: Flavor) -> Parsed {
        self.nested(|parser| parser.sequence_inside(flavor))
    }

    fn sequence_inside(&mut self, flavor: Flavor) -> Parsed {
        let mark = self.mark();
        self.element(flavor)?;
        while !(flavor == Flavor::Directive && self.current.starts_line) {
            let start = self.mark();
            match self.current.kind {
                Kind::BinaryOperator => {
                    self.eat();
                    self.finish(Node::BinaryOperator, start);
                }
                Kind::InfixQuestion => {
                    self.eat();
                    self.sequence(flavor)?;
                    self.expect(Kind::Colon)?;
                    self.finish(Node::PendingTernary, start);
                }
                Kind::Equal if self.pattern == Matching::None => {
                    self.eat();
                    self.finish(Node::Assignment, start);
                }
                Kind::Arrow => self.arrow()?,
                Kind::Keyword | Kind::Identifier => match self.text() {
                    "is" => {
                        self.eat();
                        self.finish(Node::PendingIs, start);
                        self.ty()?;
                        continue;
                    }
                    "as" => {
                        self.eat();
                        if self.is_any(&[Kind::PostfixQuestion, Kind::Exclamation]) {
                            self.eat();
                        }
                        self.finish(Node::PendingAs, start);
                        self.ty()?;
                        continue;
                    }
                    "throws" => self.arrow()?,
                    "async" if self.peek_is(Kind::Arrow) || self.after().is_word("throws") => {
                        self.arrow()?;
                    }
                    _ => break,
                },
                _ => break,
            }
            self.element(flavor)?;
        }
        if self.mark() > mark + 1 {
            let folded = fold(self.tree, self.at.source, &self.stack[mark..])?;
            self.stack.truncate(mark);
            self.stack.push(folded);
        }
        Ok(())
    }

    fn arrow(&mut self) -> Parsed {
        let mark = self.mark();
        self.effects()?;
        self.expect(Kind::Arrow)?;
        self.finish(Node::ArrowOperator, mark);
        Ok(())
    }

    fn starts_nonisolated_type(&self) -> bool {
        self.is_word("nonisolated") && {
            let open = self.after();
            let word = open.after();
            open.is_inline(Kind::LeftParen)
                && word.is_word("nonsending")
                && word.after().is_inline(Kind::RightParen)
        }
    }

    fn type_expression(&mut self) -> Parsed {
        let mark = self.mark();
        self.ty()?;
        self.finish(Node::TypeExpr, mark);
        Ok(())
    }

    fn element(&mut self, flavor: Flavor) -> Parsed {
        let starts_type =
            self.is(Kind::At) || self.is_word("inout") || self.starts_nonisolated_type();
        if starts_type && { self.at }.can_parse_type() {
            return self.type_expression();
        }
        let mark = self.mark();
        let kind = match self.word() {
            "await" => Node::Await,
            "try" => Node::Try,
            "unsafe" if self.prefixes_expression(flavor, true, false) => Node::Unsafe,
            "borrow" | "_borrow" if self.prefixes_expression(flavor, false, true) => Node::Borrow,
            "copy" if self.prefixes_expression(flavor, false, true) => Node::Copy,
            "consume" | "_move" if self.prefixes_expression(flavor, false, true) => Node::Consume,
            "each" if self.prefixes_expression(flavor, false, true) => Node::PackElementExpr,
            "any"
                if self.prefixes_expression(flavor, false, true)
                    || self.peek().text(self.source) == "~" =>
            {
                return self.type_expression();
            }
            "repeat" => {
                self.eat();
                self.expression(flavor)?;
                self.finish(Node::PackExpansionExpr, mark);
                return Ok(());
            }
            _ => return self.unary(flavor),
        };
        self.eat();
        if kind == Node::Try && self.is_any(&[Kind::PostfixQuestion, Kind::Exclamation]) {
            self.eat();
        }
        self.nested(|parser| parser.element(flavor))?;
        self.finish(kind, mark);
        Ok(())
    }

    fn unary(&mut self, flavor: Flavor) -> Parsed {
        let mark = self.mark();
        match (self.current.kind, self.word()) {
            (_, "if") => return self.if_expression(),
            (_, "switch") => return self.switch_expression(),
            (Kind::PrefixAmpersand, _) => {
                self.eat();
                self.nested(|parser| parser.unary(flavor))?;
                self.finish(Node::InOut, mark);
            }
            (Kind::PrefixOperator, _) => {
                self.eat();
                self.nested(|parser| parser.unary(flavor))?;
                self.finish(Node::PrefixOperator, mark);
            }
            (Kind::Backslash, _) => return self.key_path(),
            _ => {
                self.primary(flavor)?;
                self.postfix(mark, flavor)?;
            }
        }
        Ok(())
    }

    /// Reads arguments up to the bracket that closes them.
    pub(super) fn arguments(&mut self, flavor: Flavor) -> Parsed {
        let mark = self.mark();
        while !self.is_any(&[Kind::RightParen, Kind::RightSquare]) {
            let argument = self.mark();
            if self.is_argument_label() && self.peek_is(Kind::Colon) {
                self.eat_as(Kind::Identifier);
                self.eat();
            } else {
                self.take(Kind::Colon);
            }
            let next = self.peek().kind;
            if self.current.kind.is_operator()
                && matches!(next, Kind::Comma | Kind::RightParen | Kind::RightSquare)
            {
                let name = self.mark();
                self.eat();
                self.finish(Node::Reference, name);
            } else {
                self.expression(flavor)?;
            }
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::Argument, argument);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::ArgumentList, mark);
        Ok(())
    }

    pub(super) fn initializer(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::Equal)?;
        self.plain_expression(Flavor::Basic)?;
        self.finish(Node::InitializerClause, mark);
        Ok(())
    }
}
