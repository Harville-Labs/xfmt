/// A part of a YAML file, in the order it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Directive,
    /// `---`
    Start,
    /// `...`
    Finish,
    /// The key of a mapping, with the anchor and tag in front of it, but without the `:`.
    Key,
    /// The `-` of a sequence.
    Dash,
    /// The anchor or tag of the value after it.
    Property,
    /// A plain or quoted scalar, or an alias.
    Scalar,
    /// A `|` or `>` scalar, from its header to the end of its last line.
    Block,
    /// A `[` or `{` collection.
    Flow,
    /// A comment on a line of its own.
    Comment,
    /// A comment after something else.
    Trailing,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Event {
    pub(super) kind: Kind,
    /// Whether this key or dash is the first of its collection.
    pub(super) opens: bool,
    /// Whether a blank line comes before it.
    pub(super) has_blank: bool,
    /// How many collections it is inside. A key or dash is not inside its own collection.
    pub(super) depth: u32,
    pub(super) start: u32,
    pub(super) end: u32,
    /// The column of a comment, the indentation of the text of a block, or 0.
    pub(super) column: u32,
}

impl Event {
    pub(super) fn text(self, source: &[u8]) -> &[u8] {
        &source[self.start as usize..self.end as usize]
    }
}
