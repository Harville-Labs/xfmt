mod attribute;
mod children;
mod display;
mod element;
mod facts;
mod tag;
mod verify;

use std::ops::{Deref, DerefMut};

use self::{display::Display, facts::Facts};
pub(super) use self::{
    facts::{Names, facts},
    verify::same_meaning,
};
use super::layout::Layout;

/// Lays out the markup of a Vue file.
pub(super) struct Page<'a, 'b> {
    layout: &'b mut Layout<'a>,
    facts: &'b [Facts],
}

impl<'a, 'b> Page<'a, 'b> {
    pub(super) fn new(layout: &'b mut Layout<'a>, facts: &'b [Facts]) -> Self {
        Self { layout, facts }
    }

    fn fact(&self, id: u32) -> &'b Facts {
        &self.facts[id as usize]
    }

    fn first(&self, id: u32) -> Option<u32> {
        self.fact(id).children.first().copied()
    }

    fn last(&self, id: u32) -> Option<u32> {
        self.fact(id).children.last().copied()
    }
}

impl<'a> Deref for Page<'a, '_> {
    type Target = Layout<'a>;

    fn deref(&self) -> &Self::Target {
        self.layout
    }
}

impl DerefMut for Page<'_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.layout
    }
}
