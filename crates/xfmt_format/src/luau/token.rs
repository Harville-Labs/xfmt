#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Eof,
    Name,
    Number,
    String,
    LongString,
    /// The whole of a backtick string without values.
    PlainTemplate,
    /// The text of a backtick string up to its first `{`.
    TemplateStart,
    TemplateMiddle,
    TemplateEnd,

    And,
    Break,
    Do,
    Else,
    Elseif,
    End,
    False,
    For,
    Function,
    If,
    In,
    Local,
    Nil,
    Not,
    Or,
    Repeat,
    Return,
    Then,
    True,
    Until,
    While,

    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    LeftSquare,
    RightSquare,
    Comma,
    Semicolon,
    Colon,
    DoubleColon,
    Period,
    Concat,
    Dots,
    Arrow,
    Question,
    At,
    Pipe,
    Ampersand,
    Tilde,
    Hash,
    Plus,
    Minus,
    Star,
    Slash,
    DoubleSlash,
    Percent,
    Caret,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
    Assign,
    /// `+=` and the like.
    Update,
}

impl Kind {
    pub(super) fn is_separator(self) -> bool {
        matches!(self, Self::Comma | Self::Semicolon)
    }

    /// Whether it is an operator between two values, which moves past a comment at its line's end.
    pub(super) fn joins_operands(self) -> bool {
        matches!(
            self,
            Self::And
                | Self::Or
                | Self::Concat
                | Self::Plus
                | Self::Minus
                | Self::Star
                | Self::Slash
                | Self::DoubleSlash
                | Self::Percent
                | Self::Caret
                | Self::Tilde
                | Self::Less
                | Self::LessEqual
                | Self::Greater
                | Self::GreaterEqual
                | Self::Equal
                | Self::NotEqual
        )
    }

    pub fn is_literal(self) -> bool {
        matches!(
            self,
            Self::Nil | Self::True | Self::False | Self::Number | Self::String | Self::LongString
        )
    }

    pub(super) fn ends_block(self) -> bool {
        matches!(
            self,
            Self::Eof | Self::End | Self::Else | Self::Elseif | Self::Until
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Token {
    pub start: u32,
    pub end: u32,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Comment {
    pub start: u32,
    pub end: u32,
    /// Whether it is written as `--[[ ... ]]`.
    pub is_block: bool,
}

pub(super) fn slice(source: &[u8], start: u32, end: u32) -> &[u8] {
    source.get(start as usize..end as usize).unwrap_or_default()
}

impl Token {
    /// Whether the token is a text that can go on over several lines.
    pub(super) fn has_line_breaks(self) -> bool {
        matches!(
            self.kind,
            Kind::LongString
                | Kind::String
                | Kind::PlainTemplate
                | Kind::TemplateStart
                | Kind::TemplateMiddle
                | Kind::TemplateEnd
        )
    }

    pub fn text(self, source: &[u8]) -> &[u8] {
        slice(source, self.start, self.end)
    }
}

impl Comment {
    pub fn text(self, source: &[u8]) -> &[u8] {
        slice(source, self.start, self.end)
    }
}

pub(super) fn keyword(word: &[u8]) -> Option<Kind> {
    Some(match word {
        b"and" => Kind::And,
        b"break" => Kind::Break,
        b"do" => Kind::Do,
        b"else" => Kind::Else,
        b"elseif" => Kind::Elseif,
        b"end" => Kind::End,
        b"false" => Kind::False,
        b"for" => Kind::For,
        b"function" => Kind::Function,
        b"if" => Kind::If,
        b"in" => Kind::In,
        b"local" => Kind::Local,
        b"nil" => Kind::Nil,
        b"not" => Kind::Not,
        b"or" => Kind::Or,
        b"repeat" => Kind::Repeat,
        b"return" => Kind::Return,
        b"then" => Kind::Then,
        b"true" => Kind::True,
        b"until" => Kind::Until,
        b"while" => Kind::While,
        _ => return None,
    })
}
