use std::ops::Range;

use super::token::PieceKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Indents {
    Block,
    Continuation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BreakKind {
    Open(Indents),
    Close { must_break: bool },
    Continue,
    Same,
    Reset,
    Contextual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Newlines {
    Elective { ignores_source: bool },
    Soft { count: u32, is_from_source: bool },
    Hard(u32),
}

impl Newlines {
    pub fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Elective { .. }, _) => other,
            (_, Self::Elective { .. }) => self,
            (
                Self::Soft {
                    count: first,
                    is_from_source: is_first,
                },
                Self::Soft {
                    count: second,
                    is_from_source: is_second,
                },
            ) => Self::Soft {
                count: match (is_first, is_second) {
                    (true, true) => first + second,
                    (true, false) => first,
                    (false, true) => second,
                    (false, false) => first.max(second),
                },
                is_from_source: is_first || is_second,
            },
            (Self::Soft { count, .. }, Self::Hard(other))
            | (Self::Hard(other), Self::Soft { count, .. }) => Self::Hard(count.max(other)),
            (Self::Hard(first), Self::Hard(second)) => Self::Hard(first + second),
        }
    }
}

/// What the printer is told, in the order of the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    Syntax {
        start: u32,
        end: u32,
    },
    Comment {
        index: u32,
        ends_line: bool,
    },
    Verbatim {
        index: u32,
    },
    Open {
        is_consistent: bool,
    },
    Close,
    Break {
        kind: BreakKind,
        size: u8,
        newlines: Newlines,
    },
    Space {
        size: u8,
        is_flexible: bool,
    },
    DisableBreaking {
        allows_source: bool,
    },
    EnableBreaking,
    ContextStart,
    ContextEnd,
    ListStart,
    ListEnd {
        is_collection: bool,
        has_comma: bool,
        is_single: bool,
    },
}

pub(super) const ELECTIVE: Newlines = Newlines::Elective {
    ignores_source: false,
};
pub(super) const IGNORED: Newlines = Newlines::Elective {
    ignores_source: true,
};
pub(super) const SOFT: Newlines = Newlines::Soft {
    count: 1,
    is_from_source: false,
};

pub(super) const OPEN: Item = Item::Open {
    is_consistent: false,
};
pub(super) const SPACE: Item = Item::Space {
    size: 1,
    is_flexible: false,
};

pub(super) const BLOCK: BreakKind = BreakKind::Open(Indents::Block);
pub(super) const CONTINUATION: BreakKind = BreakKind::Open(Indents::Continuation);
pub(super) const CLOSE: BreakKind = BreakKind::Close { must_break: true };
pub(super) const MAY_CLOSE: BreakKind = BreakKind::Close { must_break: false };

impl BreakKind {
    /// A break that is a space when it doesn't break the line.
    pub const fn spaced(self) -> Item {
        self.with(1, ELECTIVE)
    }

    /// A break that is nothing when it doesn't break the line.
    pub const fn tight(self) -> Item {
        self.with(0, ELECTIVE)
    }

    pub const fn with(self, size: u8, newlines: Newlines) -> Item {
        Item::Break {
            kind: self,
            size,
            newlines,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Indent {
    Spaces(u32),
    Tabs(u32),
}

impl Indent {
    pub fn strip(self, line: &str) -> Option<&str> {
        let (blank, count) = match self {
            Self::Spaces(count) => (b' ', count as usize),
            Self::Tabs(count) => (b'\t', count as usize),
        };
        let start = line.as_bytes().get(..count)?;
        start
            .iter()
            .all(|byte| *byte == blank)
            .then(|| &line[count..])
    }
}

/// A comment, or comments of one kind on lines that follow each other.
#[derive(Debug, Clone)]
pub(super) struct Comment {
    pub kind: PieceKind,
    pub indent: Option<Indent>,
    /// Where the comments are in the list that all of them share.
    pub parts: Range<u32>,
    pub width: usize,
}

/// Code that stays as it is because a comment turns the formatter off.
#[derive(Debug, Clone, Copy)]
pub(super) struct Verbatim {
    pub start: u32,
    pub end: u32,
}
