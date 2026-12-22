use xfmt_layout::{Origin, Text};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Name,
    Number,
    String,
    Ellipsis,
    CloseParen,
    CloseBracket,
    CloseBrace,
    OpenParen,
    OpenBracket,
    OpenBrace,
    Comma,
    Colon,
    Dot,
    Assign,
    AugmentedAssign,
    Arrow,
    Walrus,
    At,
    Star,
    DoubleStar,
    Minus,
    Plus,
    Tilde,
    Slash,
    DoubleSlash,
    Percent,
    Shift,
    Ampersand,
    Caret,
    Pipe,
    Compare,
    And,
    Or,
    Not,
    In,
    Is,
    If,
    Else,
    For,
    As,
    From,
    Import,
    Lambda,
    Yield,
    Await,
    Async,
    Keyword,
    End,
}

impl Kind {
    pub(crate) fn ends_operand(self) -> bool {
        self as u8 <= Kind::CloseBrace as u8
    }

    pub(crate) fn opens(self) -> bool {
        matches!(
            self,
            Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace
        )
    }

    pub(crate) fn closes(self) -> bool {
        matches!(
            self,
            Kind::CloseParen | Kind::CloseBracket | Kind::CloseBrace
        )
    }
}

pub(crate) const MULTILINE: u8 = 1;
pub(crate) const TRIPLE: u8 = 2;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Token {
    pub(crate) kind: Kind,
    pub(crate) flags: u8,
    pub(crate) space: bool,
    pub(crate) scratch: bool,
    /// Bytes in the source, also when the printed text lives in the scratch buffer.
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) text_start: u32,
    pub(crate) text_end: u32,
    pub(crate) width: u32,
    pub(crate) pair: u32,
}

impl Token {
    pub(crate) fn text(&self) -> Text {
        Text {
            origin: if self.scratch {
                Origin::Scratch
            } else {
                Origin::Source
            },
            start: self.text_start,
            end: self.text_end,
        }
    }

    pub(crate) fn source<'a>(&self, source: &'a [u8]) -> &'a [u8] {
        &source[self.start as usize..self.end as usize]
    }

    pub(crate) fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Comment {
    pub(crate) start: u32,
    pub(crate) end: u32,
    /// The first token after the comment.
    pub(crate) before: u32,
    pub(crate) own_line: bool,
    /// Line breaks between this comment and whatever precedes it.
    pub(crate) newlines: u32,
    pub(crate) column: u32,
}
