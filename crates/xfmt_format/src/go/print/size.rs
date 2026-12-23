use super::{Blank, FRESH, Printer, State};
use crate::go::tree::{Id, List, Node};

/// The largest size that counts as one line in a list.
pub(super) const ONE_LINE: u32 = 1_000_000;

impl Printer<'_> {
    /// Returns how many characters a node takes if it fits on one line of `limit` characters
    /// without its comments, or more than `limit`.
    pub(super) fn size(&mut self, id: Id, limit: u32) -> u32 {
        let known = self.buffers.sizes[id.index()];
        if known > 0 {
            return known - 1;
        }
        let size = self.measure(id, limit);
        self.buffers.sizes[id.index()] = size + 1;
        size
    }

    fn measure(&mut self, id: Id, limit: u32) -> u32 {
        let is_statement = matches!(
            self.tree.node(id),
            Node::Declaration(_)
                | Node::Empty { .. }
                | Node::Labeled { .. }
                | Node::Expression(_)
                | Node::Send { .. }
                | Node::Step { .. }
                | Node::Assign { .. }
                | Node::Go(_)
                | Node::Defer(_)
                | Node::Return(_)
                | Node::Branch(_)
                | Node::Block(_)
                | Node::If { .. }
                | Node::Switch { .. }
                | Node::TypeSwitch { .. }
                | Node::Select(_)
                | Node::For { .. }
                | Node::Range { .. }
        );
        let outer = std::mem::replace(
            &mut self.state,
            State {
                measured: Some((0, limit)),
                ..FRESH
            },
        );
        if is_statement {
            self.state.indent = i32::from(matches!(self.tree.node(id), Node::Labeled { .. }));
            self.statement(id, false);
        } else {
            self.expression(id);
        }
        if self.state.blanks.has_break() {
            self.give_up();
        }
        let size = self.state.measured.map_or(0, |(size, _)| size);
        self.state = outer;
        size
    }

    pub(super) fn count(&mut self, length: u32) {
        if let Some((size, _)) = &mut self.state.measured {
            *size = size.saturating_add(length);
        }
    }

    /// Notes that the node being measured takes more than one line.
    pub(super) fn give_up(&mut self) {
        if let Some((size, limit)) = &mut self.state.measured {
            *size = (*size).max(*limit + 1);
        }
    }

    /// Whether the node being measured is known not to fit, so that the rest doesn't matter.
    pub(super) fn is_over(&self) -> bool {
        self.state
            .measured
            .is_some_and(|(size, limit)| size > limit)
    }

    /// Estimates the size of a function's body if it goes on one line.
    pub(super) fn body_size(&mut self, body: Id, statements: List, limit: u32) -> u32 {
        if self.first_line(body) != self.last_line(body) || statements.len() > 5 {
            return limit + 1;
        }
        let mut size = self.comment_size_before(self.position(self.tree.last(body)));
        for (index, &statement) in self.tree.items(statements).iter().enumerate() {
            if size > limit {
                break;
            }
            if index > 0 {
                size += 2;
            }
            size += self.size(statement, limit);
        }
        size
    }

    /// Moves to the column for a comment behind a field or declaration. That comment ends the
    /// line, so a node with one never fits.
    pub(super) fn remark(&mut self, columns: usize, blank: Blank) {
        for _ in 0..columns {
            self.blank(blank);
        }
        self.give_up();
    }
}
