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
    /// Reads the operator or bracket that starts with these bytes, and its length.
    pub(crate) fn of_operator(byte: u8, second: u8, third: u8) -> Option<(Self, usize)> {
        let kind = SINGLE[usize::from(byte)];
        if !DOUBLES[usize::from(second)] || kind as u8 <= Self::Comma as u8 {
            return (kind != Self::End).then_some((kind, 1));
        }
        let pair = match (byte, second) {
            (b':', b'=') => Self::Walrus,
            (b'-', b'>') => Self::Arrow,
            (b'.', b'.') if third == b'.' => return Some((Self::Ellipsis, 3)),
            (b'=' | b'!' | b'<' | b'>', b'=') => Self::Compare,
            (b'*' | b'/' | b'<' | b'>', _) if byte == second => {
                if third == b'=' {
                    return Some((Self::AugmentedAssign, 3));
                }
                match byte {
                    b'*' => Self::DoubleStar,
                    b'/' => Self::DoubleSlash,
                    _ => Self::Shift,
                }
            }
            (b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^' | b'@', b'=') => {
                Self::AugmentedAssign
            }
            _ => return (kind != Self::End).then_some((kind, 1)),
        };
        Some((pair, 2))
    }

    pub(crate) fn ends_operand(self) -> bool {
        self as u8 <= Kind::CloseBrace as u8
    }

    pub(crate) fn opens(self) -> bool {
        matches!(self, Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace)
    }

    pub(crate) fn closes(self) -> bool {
        matches!(
            self,
            Kind::CloseParen | Kind::CloseBracket | Kind::CloseBrace
        )
    }
}

/// The kind of each byte that is an operator or bracket by itself.
static SINGLE: [Kind; 256] = {
    let mut table = [Kind::End; 256];
    let singles = [
        (b'(', Kind::OpenParen),
        (b'[', Kind::OpenBracket),
        (b'{', Kind::OpenBrace),
        (b')', Kind::CloseParen),
        (b']', Kind::CloseBracket),
        (b'}', Kind::CloseBrace),
        (b',', Kind::Comma),
        (b':', Kind::Colon),
        (b'.', Kind::Dot),
        (b'=', Kind::Assign),
        (b'*', Kind::Star),
        (b'/', Kind::Slash),
        (b'<', Kind::Compare),
        (b'>', Kind::Compare),
        (b'+', Kind::Plus),
        (b'-', Kind::Minus),
        (b'~', Kind::Tilde),
        (b'%', Kind::Percent),
        (b'&', Kind::Ampersand),
        (b'|', Kind::Pipe),
        (b'^', Kind::Caret),
        (b'@', Kind::At),
    ];
    let mut at = 0;
    while at < singles.len() {
        table[singles[at].0 as usize] = singles[at].1;
        at += 1;
    }
    table
};

/// The bytes that can be the second one of an operator.
static DOUBLES: [bool; 256] = {
    let mut table = [false; 256];
    let seconds = *b"=.*/<>";
    let mut at = 0;
    while at < seconds.len() {
        table[seconds[at] as usize] = true;
        at += 1;
    }
    table
};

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
