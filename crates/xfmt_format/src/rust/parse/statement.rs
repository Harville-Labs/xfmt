use super::{
    super::{
        token::Kind,
        tree::{EXTRA, FLAT, NONE, SPLIT, Shape},
    },
    Mark, Parsed, Parser, flat_if,
};

impl Parser<'_> {
    pub(super) fn statement(&mut self) -> Parsed {
        let mut mark = self.mark();
        if self.eat(Kind::Semi) {
            return Ok(self.close(mark, Shape::Empty, 0, mark.first));
        }
        let space = self.space;
        self.outer_attributes()?;
        self.space = space && self.at as u32 == mark.first;
        mark.head = self.at as u32;
        if self.is(Kind::Let) || self.is_name(b"super") && self.peek(1) == Kind::Let {
            return self.let_statement(mark);
        }
        if self.starts_item() {
            return self.item_after(mark);
        }
        let value = self.statement_expression()?;
        self.waiting.push(value);
        if self.is(Kind::Semi) {
            let op = self.at as u32;
            self.bump();
            return Ok(self.close(mark, Shape::ExpressionStatement, FLAT, op));
        }
        if !self.is(Kind::CloseBrace) && !self.ends_statement(value) {
            return self.unexpected();
        }
        Ok(self.close(mark, Shape::ExpressionStatement, FLAT, NONE))
    }

    /// Whether a statement can end after this expression without a semicolon.
    fn ends_statement(&self, value: u32) -> bool {
        let node = self.tree.node(value);
        let ends_in_brace = self.tokens[node.end as usize - 1].kind == Kind::CloseBrace;
        let can_end = matches!(
            node.shape,
            Shape::Block
                | Shape::If
                | Shape::Match
                | Shape::While
                | Shape::For
                | Shape::Loop
                | Shape::Macro
                | Shape::Verbatim
        );
        ends_in_brace && can_end
    }

    fn let_statement(&mut self, mark: Mark) -> Parsed {
        if !self.is(Kind::Let) {
            self.bump();
            self.gap();
        }
        self.bump();
        self.gap();
        let pattern = self.pattern()?;
        self.waiting.push(pattern);
        let mut flags = 0;
        if self.eat(Kind::Colon) {
            flags |= EXTRA;
            self.gap();
            let kind = self.type_()?;
            self.waiting.push(kind);
        }
        let mut op = NONE;
        let mut has_else = false;
        if self.is(Kind::Eq) {
            op = self.at as u32;
            self.gap();
            self.bump();
            self.gap();
            let value = self.expression()?;
            self.waiting.push(value);
            if self.is(Kind::Else) {
                has_else = true;
                flags |= SPLIT;
                self.gap();
                self.bump();
                self.gap();
                let block = self.block_expression()?;
                self.waiting.push(block);
            }
        }
        self.expect(Kind::Semi)?;
        Ok(self.close(mark, Shape::LetStatement, flags | flat_if(!has_else), op))
    }
}
