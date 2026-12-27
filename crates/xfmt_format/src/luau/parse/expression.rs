use super::{
    super::{Dialect, token::Kind, tree::Node},
    Mark, Parsed, Parser,
};

const LOWEST: u8 = 1;
const UNARY: u8 = 11;
const POWER: u8 = 12;

impl Parser<'_> {
    pub(super) fn expression(&mut self) -> Parsed {
        self.binary(LOWEST)
    }

    /// The precedence of the operator that comes next and how many tokens it takes.
    fn operator(&self) -> Option<(u8, u32)> {
        let level = match self.peek() {
            Kind::Or => 1,
            Kind::And => 2,
            Kind::Less if self.is_shift(Kind::Less) => return Some((7, 2)),
            Kind::Greater if self.is_shift(Kind::Greater) => return Some((7, 2)),
            Kind::Less
            | Kind::LessEqual
            | Kind::Greater
            | Kind::GreaterEqual
            | Kind::Equal
            | Kind::NotEqual => 3,
            Kind::Pipe if self.dialect == Dialect::Lua => 4,
            Kind::Tilde if self.dialect == Dialect::Lua => 5,
            Kind::Ampersand if self.dialect == Dialect::Lua => 6,
            Kind::Concat => 8,
            Kind::Plus | Kind::Minus => 9,
            Kind::Star | Kind::Slash | Kind::DoubleSlash | Kind::Percent => 10,
            Kind::Caret => POWER,
            _ => return None,
        };
        Some((level, 1))
    }

    fn is_shift(&self, kind: Kind) -> bool {
        self.dialect == Dialect::Lua && self.peek_at(1) == kind && self.is_joined(1)
    }

    /// Reads operands and the operators between them that bind at least as tightly as `least`.
    fn binary(&mut self, least: u8) -> Parsed {
        self.nested(|p| {
            let mark = p.mark();
            p.unary()?;
            while let Some((level, _)) = p.operator().filter(|&(level, _)| level >= least) {
                while let Some((_, length)) = p.operator().filter(|&(next, _)| next == level) {
                    p.at += length;
                    p.binary(if level == POWER { POWER } else { level + 1 })?;
                }
                p.finish(mark, Node::Binary);
            }
            Ok(())
        })
    }

    fn unary(&mut self) -> Parsed {
        let is_operator = match self.peek() {
            Kind::Not | Kind::Minus | Kind::Hash => true,
            Kind::Tilde => self.dialect == Dialect::Lua,
            _ => false,
        };
        if !is_operator {
            return self.cast();
        }
        let mark = self.mark();
        self.advance();
        self.binary(UNARY)?;
        self.finish(mark, Node::Unary);
        Ok(())
    }

    fn cast(&mut self) -> Parsed {
        let mark = self.mark();
        self.simple()?;
        let is_label = self.dialect == Dialect::Lua && self.peek_at(2) == Kind::DoubleColon;
        if !is_label && self.take(Kind::DoubleColon) {
            self.type_()?;
            self.finish(mark, Node::Cast);
        }
        Ok(())
    }

    fn simple(&mut self) -> Parsed {
        let mark = self.mark();
        let kind = match self.peek() {
            kind if kind.is_literal() => {
                self.advance();
                Node::Literal
            }
            Kind::PlainTemplate => {
                self.advance();
                Node::Template
            }
            Kind::TemplateStart => {
                self.template()?;
                Node::Template
            }
            Kind::Dots => {
                self.advance();
                Node::Vararg
            }
            Kind::LeftBrace => return self.table(),
            Kind::If => {
                self.if_expression()?;
                Node::IfExpression
            }
            Kind::Function | Kind::At => {
                while self.peek() == Kind::At {
                    self.attribute()?;
                }
                self.expect(Kind::Function, "a function should follow this")?;
                self.function_body()?;
                Node::Closure
            }
            _ => return self.chain(),
        };
        self.finish(mark, kind);
        Ok(())
    }

    fn template(&mut self) -> Parsed {
        loop {
            self.advance();
            self.expression()?;
            if self.take(Kind::TemplateEnd) {
                return Ok(());
            }
            if self.peek() != Kind::TemplateMiddle {
                return self.error("`}` should end this value");
            }
        }
    }

    fn if_expression(&mut self) -> Parsed {
        loop {
            self.advance();
            self.condition()?;
            self.expect(Kind::Then, "`then` should follow this condition")?;
            self.expression()?;
            if self.peek() != Kind::Elseif {
                break;
            }
        }
        self.expect(Kind::Else, "`else` should follow, as this `if` is a value")?;
        self.expression()
    }

    /// Reads a name or an expression in parentheses with every member and call after it.
    pub(super) fn chain(&mut self) -> Parsed {
        let mark = self.mark();
        match self.peek() {
            Kind::Name => {
                self.advance();
                self.finish(mark, Node::Name);
            }
            Kind::LeftParen => {
                self.advance();
                self.expression()?;
                self.expect(Kind::RightParen, "`)` should stand here")?;
                self.finish(mark, Node::Parenthesized);
            }
            _ => return self.error("a value should stand here"),
        }
        let mut has_links = false;
        while self.link()? {
            has_links = true;
        }
        if has_links {
            self.finish(mark, Node::Chain);
        }
        Ok(())
    }

    fn link(&mut self) -> Parsed<bool> {
        let mark = self.mark();
        let kind = match self.peek() {
            Kind::Period => {
                self.advance();
                self.name()?;
                Node::Member
            }
            Kind::LeftSquare => {
                self.advance();
                self.expression()?;
                self.expect(Kind::RightSquare, "`]` should stand here")?;
                Node::Index
            }
            Kind::Colon => {
                self.advance();
                self.name()?;
                if self.is_instantiation() {
                    self.instantiation()?;
                }
                self.arguments()?;
                Node::Method
            }
            Kind::LeftParen | Kind::LeftBrace | Kind::String | Kind::LongString => {
                self.arguments()?;
                Node::Call
            }
            Kind::Less if self.is_instantiation() => {
                self.instantiation()?;
                return Ok(true);
            }
            _ => return Ok(false),
        };
        self.finish(mark, kind);
        Ok(true)
    }

    fn is_instantiation(&self) -> bool {
        self.dialect == Dialect::Luau
            && self.peek() == Kind::Less
            && self.peek_at(1) == Kind::Less
            && self.is_joined(1)
    }

    /// Reads types for a call, as in `f<<number>>()`.
    fn instantiation(&mut self) -> Parsed {
        let mark = self.mark();
        self.advance();
        self.type_arguments()?;
        self.expect(Kind::Greater, "`>>` should end these types")?;
        self.finish(mark, Node::Instantiation);
        Ok(())
    }

    pub(super) fn arguments(&mut self) -> Parsed {
        let mark = self.mark();
        match self.peek() {
            Kind::LeftBrace => self.table()?,
            Kind::String | Kind::LongString => {
                self.advance();
                self.finish(mark, Node::Literal);
            }
            _ => {
                self.expect(Kind::LeftParen, "a call should follow the name of a method")?;
                if self.peek() != Kind::RightParen {
                    self.expression()?;
                    while self.take(Kind::Comma) {
                        self.expression()?;
                    }
                }
                self.expect(Kind::RightParen, "`)` should end these arguments")?;
            }
        }
        self.finish(mark, Node::Arguments);
        Ok(())
    }

    fn table(&mut self) -> Parsed {
        self.nested(|p| {
            let mark = p.mark();
            p.advance();
            while p.peek() != Kind::RightBrace {
                let field = p.mark();
                p.field(field)?;
                if !p.peek().is_separator() {
                    break;
                }
                p.advance();
            }
            p.expect(Kind::RightBrace, "`}` should end this table")?;
            p.finish(mark, Node::Table);
            Ok(())
        })
    }

    fn field(&mut self, mark: Mark) -> Parsed {
        let kind = if self.peek() == Kind::Name && self.peek_at(1) == Kind::Assign {
            self.at += 2;
            Node::NamedField
        } else if self.take(Kind::LeftSquare) {
            self.expression()?;
            self.expect(Kind::RightSquare, "`]` should end this key")?;
            self.expect(Kind::Assign, "`=` should follow this key")?;
            Node::KeyedField
        } else {
            Node::Item
        };
        self.expression()?;
        self.finish(mark, kind);
        Ok(())
    }
}
