/// White space that waits for the next token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Blank {
    Dropped,
    Space,
    /// The end of a column.
    Column,
    Line,
    /// A line break that also ends the columns above it.
    Section,
    Indent,
    Unindent,
}

const CAPACITY: usize = 16;

#[derive(Clone, Copy)]
pub(super) struct Blanks {
    items: [Blank; CAPACITY],
    length: usize,
}

impl Blanks {
    pub(super) const EMPTY: Self = Self {
        items: [Blank::Dropped; CAPACITY],
        length: 0,
    };

    pub(super) fn len(&self) -> usize {
        self.length
    }

    pub(super) fn is_full(&self) -> bool {
        self.length == CAPACITY
    }

    pub(super) fn push(&mut self, blank: Blank) {
        self.items[self.length] = blank;
        self.length += 1;
    }

    pub(super) fn all(&self) -> &[Blank] {
        &self.items[..self.length]
    }

    pub(super) fn all_mut(&mut self) -> &mut [Blank] {
        &mut self.items[..self.length]
    }

    pub(super) fn has_break(&self) -> bool {
        let is_break = |blank: &Blank| matches!(blank, Blank::Line | Blank::Section);
        self.all().iter().any(is_break)
    }

    pub(super) fn remove_first(&mut self, count: usize) {
        self.items.copy_within(count..self.length, 0);
        self.length -= count;
    }
}
