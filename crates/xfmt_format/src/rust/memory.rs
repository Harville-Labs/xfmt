use std::{collections::HashMap, rc::Rc};

use super::{tree::Id, writer::Piece};

/// Remembers how blocks were laid out, so that a block inside many layouts that are compared
/// is not laid out again for each.
#[derive(Default)]
pub(super) struct Memory {
    blocks: HashMap<(Id, usize), Option<Rc<Piece>>>,
}

impl Memory {
    pub(super) fn recall(&self, id: Id, margin: usize) -> Option<&Rc<Piece>> {
        self.blocks.get(&(id, margin))?.as_ref()
    }

    /// Whether the block has been laid out before and so is likely to be needed again.
    pub(super) fn wants(&mut self, id: Id, margin: usize) -> bool {
        let is_known = self.blocks.contains_key(&(id, margin));
        if !is_known {
            self.blocks.insert((id, margin), None);
        }
        is_known
    }

    pub(super) fn keep(&mut self, id: Id, margin: usize, piece: Piece) {
        self.blocks.insert((id, margin), Some(Rc::new(piece)));
    }
}
