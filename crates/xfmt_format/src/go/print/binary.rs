use super::{Blank, Printer};
use crate::go::{
    token::Kind,
    tree::{At, Id, Mix, Node},
};

/// An operator with its right side, which waits until the left side is written.
struct Pending {
    operator: At,
    right: Id,
    depth: u32,
    has_spaces: bool,
}

/// The lowest precedence without spaces around its operators.
fn cutoff(mix: Mix, depth: u32) -> u8 {
    if mix.clash > 0 {
        return mix.clash + 1;
    }
    match (mix.has_sums && mix.has_products, depth) {
        (true, 1) => 5,
        (false, 1) => 6,
        _ => 4,
    }
}

impl Printer<'_> {
    /// Writes a chain of operators from the left, without nesting a call for each.
    pub(super) fn binary(&mut self, id: Id, depth: u32) {
        let mut waiting = Vec::new();
        let (mut id, mut depth) = (id, depth);
        while let Node::Binary {
            left,
            operator,
            right,
            mix,
        } = self.tree.node(id)
        {
            let precedence = self.kind_of(operator).precedence();
            waiting.push(Pending {
                operator,
                right,
                depth,
                has_spaces: precedence < cutoff(mix, depth),
            });
            if self.precedence_of(left) != precedence {
                depth += 1;
            }
            id = left;
        }
        self.value(id, depth);
        while let Some(pending) = waiting.pop() {
            self.operator(&pending);
        }
    }

    fn precedence_of(&self, id: Id) -> u8 {
        match self.tree.node(id) {
            Node::Binary { operator, .. } => self.kind_of(operator).precedence(),
            _ => 0,
        }
    }

    fn operator(&mut self, pending: &Pending) {
        let mut has_space = pending.has_spaces;
        if has_space {
            self.space();
        }
        let before = self.state.position.line;
        let after = self.first_line(pending.right);
        self.placed(pending.operator);
        let is_broken = before != after
            && before > 0
            && self.break_line(after, 1, Some(Blank::Indent), true) > 0;
        has_space &= !is_broken;
        if has_space {
            self.space();
        }
        self.value(pending.right, pending.depth + 1);
        if is_broken {
            self.blank(Blank::Unindent);
        }
    }

    /// Writes `low:high:max` between brackets.
    pub(super) fn slice(&mut self, parts: [Option<Id>; 3], depth: u32) {
        let is_binary = |id: &Id| matches!(self.tree.node(*id), Node::Binary { .. });
        let mut known = parts.iter().flatten();
        let has_spaces = depth <= 1 && known.clone().count() > 1 && known.any(is_binary);
        let count = if parts[2].is_some() { 3 } else { 2 };
        for (index, part) in parts.iter().take(count).enumerate() {
            if index > 0 {
                if has_spaces && parts[index - 1].is_some() {
                    self.space();
                }
                self.symbol(Kind::Colon, ":");
                if has_spaces && part.is_some() {
                    self.space();
                }
            }
            if let Some(part) = *part {
                self.value(part, depth + 1);
            }
        }
    }
}
