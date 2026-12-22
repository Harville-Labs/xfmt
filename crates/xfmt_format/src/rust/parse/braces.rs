use super::{
    super::{
        token::DROPPED,
        tree::{FLAT, Id, NONE, Shape},
    },
    Parser,
    expression::LIST_WIDTH,
};

impl Parser<'_> {
    /// Leaves out the braces around a lone expression in the one-line form, and returns the
    /// expression.
    pub(super) fn unbraced(&mut self, body: Id) -> Option<Id> {
        let mut inner = None;
        let mut body = body;
        while let Some(expression) = self.lone_expression(body) {
            let block = self.tree.node(body);
            if block.has(FLAT) && self.width(block.first, block.end) <= 2 * LIST_WIDTH {
                self.drop_pair(block.op as usize, block.end as usize - 1);
            }
            inner = Some(expression);
            body = expression;
        }
        inner
    }

    /// Returns the expression that is all a plain block holds.
    fn lone_expression(&self, block: Id) -> Option<Id> {
        let node = self.tree.node(block);
        let &[statement] = self.tree.kids(block) else {
            return None;
        };
        let inner = self.tree.node(statement);
        let (open, close) = (self.tokens[node.op.min(node.end) as usize], node.end - 1);
        let is_plain = node.shape == Shape::Block
            && node.op == node.first
            && inner.shape == Shape::ExpressionStatement
            && inner.op == NONE
            && !self.is_macro_statement(statement)
            && inner.head == inner.first
            && open.comments == self.tokens[close as usize].comments;
        is_plain.then(|| self.tree.kids(statement)[0])
    }

    /// Leaves out an opening token, and the closing one just read, in the one-line form.
    pub(super) fn drop_pair(&mut self, open: usize, close: usize) {
        let before = open.checked_sub(1).map_or(0, |at| self.tokens[at].column);
        let removed = self.tokens[open].column - before;
        for at in open..=close {
            let previous = at.checked_sub(1).map(|at| self.tokens[at]);
            let previous = previous.map_or((0, 0), |token| (token.column, token.misplaced));
            let token = &mut self.tokens[at];
            token.column = if at == close {
                previous.0
            } else {
                token.column - removed
            };
            if at == open || at == close {
                token.flags |= DROPPED;
            }
            token.misplaced = previous.1 + u32::from(token.is_misplaced());
        }
    }
}
