use super::token::{Kind, NONE, Role, Token};

/// A run of tokens that would share one output line if the page were wide enough.
#[derive(Debug, Clone, Copy)]
pub(super) struct Line {
    pub first: u32,
    pub last: u32,
    /// The following line in the same list, or `NONE`.
    pub next: u32,
    pub list: u32,
    pub level: u16,
    /// Whether this is the rest of a statement that a conditional branch cut in two.
    pub continues: bool,
    pub declares: bool,
}

/// The file's own lines, or those of one block inside an expression.
#[derive(Debug, Clone, Copy)]
pub(super) struct List {
    pub first: u32,
    pub last: u32,
}

/// What the parser knows about the line it is reading. `count` is the number of code tokens.
#[derive(Debug, Clone, Copy)]
pub(super) struct Draft {
    pub id: u32,
    pub first: u32,
    pub count: u32,
    pub head: Kind,
    pub header_done: bool,
    pub record: Kind,
    pub assigned: bool,
    pub called: bool,
    pub constructor: bool,
    pub lambda: bool,
    pub after_do: bool,
    pub ternaries: u16,
    pub angles: u16,
    pub continues: bool,
}

impl Draft {
    pub fn new(id: u32) -> Self {
        Self {
            id,
            first: NONE,
            count: 0,
            head: Kind::End,
            header_done: false,
            record: Kind::End,
            assigned: false,
            called: false,
            constructor: false,
            lambda: false,
            after_do: false,
            ternaries: 0,
            angles: 0,
            continues: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.first == NONE
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Frame {
    Root,
    /// Statements between braces, with what opened them.
    Block(Role, Kind),
    /// The one statement that a control header without braces governs.
    Body(Kind),
    Bracket(Kind),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Scope {
    pub parent: u32,
    pub frame: Frame,
    pub open: u32,
    pub depth: u16,
    pub level: u16,
    /// The level of the closing brace.
    pub outer_level: u16,
    pub list: u32,
    pub draft: Draft,
}

/// Returns the column where a token starts in the source, with tab stops every eight columns.
pub(super) fn column(source: &[u8], token: &Token) -> usize {
    let before = &source[..token.start as usize];
    let start = memchr::memrchr(b'\n', before).map_or(0, |at| at + 1);
    before[start..].iter().fold(0, |column, &byte| match byte {
        b'\t' => (column / 8 + 1) * 8,
        0x80..=0xBF => column,
        _ => column + 1,
    })
}
