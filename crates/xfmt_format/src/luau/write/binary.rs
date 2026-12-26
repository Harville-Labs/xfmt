use super::{GroupId, Id, Node, Writer};
use crate::typescript::{Group, When};

impl Writer<'_> {
    /// Writes operands and the operators between them, with a place to break before each operator.
    pub(super) fn binary(&mut self, id: Id, is_indented: bool) {
        let operands = self.tree.children(id);
        self.leading(self.token().start);
        let target = self.target_of(operands);
        let group = self.doc.open(Group::Hugging);
        self.operand(group, operands[0], target, is_indented);
        if is_indented {
            self.doc.indent(When::BROKEN);
        }
        for &operand in &operands[1..] {
            self.trailing_before(self.tree.first(operand).start);
            self.line(true, When::BROKEN);
            self.until(self.tree.tokens_of(operand).start);
            self.space();
            self.operand(group, operand, target, true);
        }
        if is_indented {
            self.doc.dedent(When::BROKEN);
        }
        self.doc.close();
    }

    fn operand(&mut self, group: GroupId, id: Id, target: Option<Id>, is_indented: bool) {
        if target == Some(id) {
            self.group(Group::Target, |w| w.expression(id));
        } else if self.is(id, Node::Binary) {
            self.binary(id, is_indented);
        } else {
            self.group(Group::FlatInHug(group), |w| w.expression(id));
        }
    }

    /// The first or last operand, if it takes several lines whose ends the others can share.
    fn target_of(&self, operands: &[Id]) -> Option<Id> {
        let (first, last) = (operands[0], operands[operands.len() - 1]);
        if self.can_hug(last) || self.holds_lines(last) {
            Some(last)
        } else {
            self.holds_lines(first).then_some(first)
        }
    }

    /// Whether an expression is or ends in a call with a function or table on several lines.
    pub(super) fn holds_lines(&self, id: Id) -> bool {
        if !self.is(id, Node::Chain) {
            return self.is_multiline(id);
        }
        let start = self.tree.without_parentheses(self.tree.children(id)[0]);
        if self.is_multiline(start) {
            return true;
        }
        let link = self.last_child(id);
        matches!(self.tree.kind(link), Node::Call | Node::Method) && {
            let arguments = self.tree.children(self.last_child(link));
            arguments
                .iter()
                .any(|&argument| self.is_multiline(argument) || self.holds_lines(argument))
        }
    }
}
