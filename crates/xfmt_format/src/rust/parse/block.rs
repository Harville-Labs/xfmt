use super::{
    super::{
        token::Kind,
        tree::{Id, NONE, Shape},
    },
    Mark, Parsed, Parser, flat_if,
    operator::ASSIGN,
};

impl Parser<'_> {
    pub(super) fn block_expression(&mut self) -> Parsed {
        let mark = self.mark();
        self.block_from(mark)
    }

    pub(super) fn block_from(&mut self, mark: Mark) -> Parsed {
        self.enter()?;
        let op = self.at as u32;
        self.expect(Kind::OpenBrace)?;
        let has_attributes = self.inner_attributes()?;
        if !self.is(Kind::CloseBrace) {
            self.gap();
        }
        let outer = std::mem::replace(&mut self.allows_struct, true);
        while !self.is(Kind::CloseBrace) {
            let statement = self.statement()?;
            self.waiting.push(statement);
        }
        self.allows_struct = outer;
        let statements = &self.waiting[mark.waiting..];
        let is_simple = match *statements {
            [] => true,
            [only] => !has_attributes && self.is_lone_value(only),
            _ => false,
        };
        if !statements.is_empty() {
            self.gap();
        }
        self.bump();
        self.leave();
        Ok(self.close(mark, Shape::Block, flat_if(is_simple), op))
    }

    fn is_lone_value(&self, id: Id) -> bool {
        let node = self.tree.node(id);
        node.shape == Shape::ExpressionStatement
            && node.op == NONE
            && node.first == node.head
            && !self.is_macro_statement(id)
    }

    /// Whether the statement is a macro call in braces, which is no expression there.
    pub(super) fn is_macro_statement(&self, statement: Id) -> bool {
        let value = self.tree.kids(statement).first();
        value.is_some_and(|&value| {
            let value = self.tree.node(value);
            value.shape == Shape::Macro && self.tokens[value.op as usize].kind == Kind::OpenBrace
        })
    }

    /// Reads an expression that ends at a closing brace if it starts with a block.
    pub(super) fn statement_expression(&mut self) -> Parsed {
        let starts_block = match self.kind() {
            Kind::OpenBrace
            | Kind::If
            | Kind::Match
            | Kind::While
            | Kind::Loop
            | Kind::Lifetime => true,
            Kind::For => self.peek(1) != Kind::Lt,
            Kind::Unsafe | Kind::Const => self.peek(1) == Kind::OpenBrace,
            Kind::Name => self.is_name(b"try") && self.peek(1) == Kind::OpenBrace,
            _ => false,
        };
        if !starts_block {
            return self.expression();
        }
        let block = self.atom()?;
        if matches!(self.kind(), Kind::Dot | Kind::Question) {
            let left = self.postfix_after(block)?;
            return self.operation_after(left, ASSIGN);
        }
        Ok(block)
    }
}
