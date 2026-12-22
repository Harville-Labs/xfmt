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
    /// Tells a word's kind; anything that is not a keyword is a name.
    pub(crate) fn of_word(word: &[u8]) -> Self {
        match word {
            b"and" => Self::And,
            b"or" => Self::Or,
            b"not" => Self::Not,
            b"in" => Self::In,
            b"is" => Self::Is,
            b"if" => Self::If,
            b"else" => Self::Else,
            b"for" => Self::For,
            b"as" => Self::As,
            b"from" => Self::From,
            b"import" => Self::Import,
            b"lambda" => Self::Lambda,
            b"yield" => Self::Yield,
            b"await" => Self::Await,
            b"async" => Self::Async,
            b"elif" | b"while" | b"with" | b"def" | b"class" | b"return" | b"raise" | b"assert"
            | b"del" | b"global" | b"nonlocal" | b"pass" | b"break" | b"continue" | b"try"
            | b"except" | b"finally" => Self::Keyword,
            _ => Self::Name,
        }
    }

    /// Reads the operator or bracket that starts with these bytes, and its length.
    pub(crate) fn of_operator(byte: u8, second: u8, third: u8) -> Option<(Self, usize)> {
        Some(match (byte, second, third) {
            (b'(', ..) => (Self::OpenParen, 1),
            (b'[', ..) => (Self::OpenBracket, 1),
            (b'{', ..) => (Self::OpenBrace, 1),
            (b')', ..) => (Self::CloseParen, 1),
            (b']', ..) => (Self::CloseBracket, 1),
            (b'}', ..) => (Self::CloseBrace, 1),
            (b',', ..) => (Self::Comma, 1),
            (b':', b'=', _) => (Self::Walrus, 2),
            (b':', ..) => (Self::Colon, 1),
            (b'.', b'.', b'.') => (Self::Ellipsis, 3),
            (b'.', ..) => (Self::Dot, 1),
            (b'=', b'=', _) | (b'!' | b'<' | b'>', b'=', _) => (Self::Compare, 2),
            (b'=', ..) => (Self::Assign, 1),
            (b'-', b'>', _) => (Self::Arrow, 2),
            (b'*', b'*', b'=') | (b'/', b'/', b'=') | (b'<', b'<', b'=') | (b'>', b'>', b'=') => {
                (Self::AugmentedAssign, 3)
            }
            (b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^' | b'@', b'=', _) => {
                (Self::AugmentedAssign, 2)
            }
            (b'*', b'*', _) => (Self::DoubleStar, 2),
            (b'*', ..) => (Self::Star, 1),
            (b'/', b'/', _) => (Self::DoubleSlash, 2),
            (b'/', ..) => (Self::Slash, 1),
            (b'<', b'<', _) | (b'>', b'>', _) => (Self::Shift, 2),
            (b'<' | b'>', ..) => (Self::Compare, 1),
            (b'+', ..) => (Self::Plus, 1),
            (b'-', ..) => (Self::Minus, 1),
            (b'~', ..) => (Self::Tilde, 1),
            (b'%', ..) => (Self::Percent, 1),
            (b'&', ..) => (Self::Ampersand, 1),
            (b'|', ..) => (Self::Pipe, 1),
            (b'^', ..) => (Self::Caret, 1),
            (b'@', ..) => (Self::At, 1),
            _ => return None,
        })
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
