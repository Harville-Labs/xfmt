use super::{
    super::{Dialect, token::Kind, tree::Node},
    Mark, Parsed, Parser,
};
use crate::luau::DECLARATIONS;

impl Parser<'_> {
    pub(super) fn block(&mut self) -> Parsed {
        self.nested(|p| {
            let mark = p.mark();
            while !p.peek().ends_block() {
                if p.take(Kind::Semicolon) {
                    continue;
                }
                let is_last = p.peek() == Kind::Return;
                p.statement()?;
                if is_last {
                    while p.take(Kind::Semicolon) {}
                    break;
                }
            }
            p.finish(mark, Node::Block);
            Ok(())
        })
    }

    fn statement(&mut self) -> Parsed {
        let mark = self.mark();
        let kind = match self.peek() {
            Kind::If => self.conditional()?,
            Kind::While => {
                self.advance();
                self.condition()?;
                self.loop_body()?;
                Node::While
            }
            Kind::Do => {
                self.loop_body()?;
                Node::Do
            }
            Kind::For => self.numeric_or_generic()?,
            Kind::Repeat => {
                self.advance();
                self.block()?;
                self.expect(Kind::Until, "`until` should end this `repeat`")?;
                self.expression()?;
                Node::Repeat
            }
            Kind::Return => {
                self.advance();
                if !self.peek().ends_block() && self.peek() != Kind::Semicolon {
                    self.values()?;
                }
                Node::Return
            }
            Kind::Break => {
                self.advance();
                Node::Break
            }
            Kind::DoubleColon if self.dialect == Dialect::Lua => {
                self.advance();
                self.name()?;
                self.expect(Kind::DoubleColon, "`::` should end this label")?;
                Node::Label
            }
            Kind::Local | Kind::Function | Kind::At => return self.declaration(mark),
            _ => return self.expression_statement(mark),
        };
        self.finish(mark, kind);
        Ok(())
    }

    /// Reads a function or `local` with what stands in front of it.
    fn declaration(&mut self, mark: Mark) -> Parsed {
        while self.peek() == Kind::At {
            self.attribute()?;
        }
        if self.word_at(0) == b"export" {
            self.advance();
        }
        let is_constant = self.word_at(0) == b"const";
        if is_constant || self.peek() == Kind::Local {
            self.advance();
            if self.take(Kind::Function) {
                self.name()?;
                self.function_body()?;
                self.finish(mark, Node::LocalFunction);
                return Ok(());
            }
            self.bindings()?;
            if self.take(Kind::Assign) {
                self.values()?;
            }
            self.finish(mark, Node::Local);
            return Ok(());
        }
        self.expect(Kind::Function, "a function should follow this")?;
        let name = self.mark();
        self.name()?;
        while self.take(Kind::Period) {
            self.name()?;
        }
        if self.take(Kind::Colon) {
            self.name()?;
        }
        self.finish(name, Node::FunctionName);
        self.function_body()?;
        self.finish(mark, Node::Function);
        Ok(())
    }

    /// Reads a statement that starts with a word that is only sometimes a keyword.
    fn worded_statement(&mut self, mark: Mark) -> Option<Parsed> {
        let next = self.peek_at(1);
        match self.word_at(0) {
            b"type" if next == Kind::Name || next == Kind::Function => Some(self.type_alias(mark)),
            b"export" if self.word_at(1) == b"type" => {
                self.advance();
                Some(self.type_alias(mark))
            }
            b"export" if matches!(next, Kind::Local | Kind::Function) => {
                Some(self.declaration(mark))
            }
            b"export" if self.word_at(1) == b"const" => Some(self.declaration(mark)),
            b"const" if matches!(next, Kind::Name | Kind::Function) => Some(self.declaration(mark)),
            b"declare" if matches!(next, Kind::Name | Kind::Function) => {
                Some(self.error(DECLARATIONS))
            }
            b"goto" if next == Kind::Name && self.dialect == Dialect::Lua => {
                self.at += 2;
                self.finish(mark, Node::Goto);
                Some(Ok(()))
            }
            _ => None,
        }
    }

    fn type_alias(&mut self, mark: Mark) -> Parsed {
        self.advance();
        if self.take(Kind::Function) {
            self.name()?;
            self.function_body()?;
            self.finish(mark, Node::TypeFunction);
            return Ok(());
        }
        self.name()?;
        if self.peek() == Kind::Less {
            self.generics()?;
        }
        self.expect(Kind::Assign, "`=` should follow the name of this type")?;
        self.type_()?;
        self.finish(mark, Node::TypeAlias);
        Ok(())
    }

    fn expression_statement(&mut self, mark: Mark) -> Parsed {
        if self.peek() == Kind::Name
            && let Some(read) = self.worded_statement(mark)
        {
            return read;
        }
        let targets = self.mark();
        self.chain()?;
        let kind = match self.peek() {
            Kind::Assign | Kind::Comma => {
                while self.take(Kind::Comma) {
                    self.chain()?;
                }
                self.finish(targets, Node::Values);
                self.expect(Kind::Assign, "`=` should follow these names")?;
                self.values()?;
                Node::Assignment
            }
            Kind::Update => {
                self.advance();
                self.expression()?;
                Node::Update
            }
            _ => match self.last_kind() {
                Some(Node::Name) if self.word_before() == b"continue" => {
                    self.waiting.pop();
                    Node::Continue
                }
                Some(Node::Chain) if self.ends_in_call() => Node::CallStatement,
                _ => return self.error("this isn't a statement"),
            },
        };
        self.finish(mark, kind);
        Ok(())
    }

    fn word_before(&self) -> &[u8] {
        self.tree.tokens[self.at as usize - 1].text(self.source)
    }

    fn ends_in_call(&self) -> bool {
        let last = self
            .waiting
            .last()
            .and_then(|&chain| self.tree.children(chain).last());
        last.is_some_and(|&link| matches!(self.tree.kind(link), Node::Call | Node::Method))
    }

    fn conditional(&mut self) -> Parsed<Node> {
        loop {
            let mark = self.mark();
            self.advance();
            self.condition()?;
            self.expect(Kind::Then, "`then` should follow this condition")?;
            self.block()?;
            self.finish(mark, Node::IfClause);
            if self.peek() != Kind::Elseif {
                break;
            }
        }
        let mark = self.mark();
        if self.take(Kind::Else) {
            self.block()?;
            self.finish(mark, Node::ElseClause);
        }
        self.expect(Kind::End, "`end` should end this `if`")?;
        Ok(Node::If)
    }

    /// Reads a condition, or a name that a block gets if its value is true.
    pub(super) fn condition(&mut self) -> Parsed {
        let is_constant = self.word_at(0) == b"const" && self.peek_at(1) == Kind::Name;
        if !is_constant && self.peek() != Kind::Local {
            return self.expression();
        }
        let mark = self.mark();
        self.advance();
        self.binding()?;
        self.expect(Kind::Assign, "`=` should follow this name")?;
        self.expression()?;
        self.finish(mark, Node::Capture);
        Ok(())
    }

    fn loop_body(&mut self) -> Parsed {
        self.expect(Kind::Do, "`do` should stand here")?;
        self.block()?;
        self.expect(Kind::End, "`end` should end this block")
    }

    fn numeric_or_generic(&mut self) -> Parsed<Node> {
        self.advance();
        let mark = self.mark();
        self.binding()?;
        if self.take(Kind::Assign) {
            self.values()?;
            self.loop_body()?;
            return Ok(Node::NumericFor);
        }
        while self.take(Kind::Comma) {
            self.binding()?;
        }
        self.finish(mark, Node::Bindings);
        self.expect(Kind::In, "`in` should follow these names")?;
        self.values()?;
        self.loop_body()?;
        Ok(Node::GenericFor)
    }

    fn bindings(&mut self) -> Parsed {
        let mark = self.mark();
        self.binding()?;
        while self.take(Kind::Comma) {
            self.binding()?;
        }
        self.finish(mark, Node::Bindings);
        Ok(())
    }

    /// Reads a name with its type, or in Lua its attribute, as in `file <close>`.
    fn binding(&mut self) -> Parsed {
        let mark = self.mark();
        self.name()?;
        if self.take(Kind::Colon) {
            self.type_()?;
        } else if self.dialect == Dialect::Lua && self.take(Kind::Less) {
            self.name()?;
            self.expect(Kind::Greater, "`>` should end this attribute")?;
        }
        self.finish(mark, Node::Binding);
        Ok(())
    }

    pub(super) fn values(&mut self) -> Parsed {
        let mark = self.mark();
        self.expression()?;
        while self.take(Kind::Comma) {
            self.expression()?;
        }
        self.finish(mark, Node::Values);
        Ok(())
    }
}
