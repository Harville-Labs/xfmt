/// What a token is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// White space, where a printer needs to name the last thing it wrote.
    None,
    End,
    /// A semicolon that Go adds at the end of a line.
    Newline,
    Semicolon,
    Name,
    Integer,
    Float,
    Imaginary,
    Character,
    Text,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    And,
    Or,
    Caret,
    ShiftLeft,
    ShiftRight,
    AndNot,
    /// An operator with `=` behind it, such as `+=`.
    AssignWith,
    LogicalAnd,
    LogicalOr,
    Arrow,
    Increment,
    Decrement,
    Equal,
    Less,
    Greater,
    Assign,
    Not,
    Tilde,
    NotEqual,
    LessEqual,
    GreaterEqual,
    Define,
    Ellipsis,
    OpenParenthesis,
    OpenBracket,
    OpenBrace,
    Comma,
    Dot,
    CloseParenthesis,
    CloseBracket,
    CloseBrace,
    Colon,
    Break,
    Case,
    Chan,
    Const,
    Continue,
    Default,
    Defer,
    Else,
    Fallthrough,
    For,
    Func,
    Go,
    Goto,
    If,
    Import,
    Interface,
    Map,
    Package,
    Range,
    Return,
    Select,
    Struct,
    Switch,
    Type,
    Var,
}

impl Kind {
    pub(super) fn keyword(word: &[u8]) -> Self {
        match word {
            b"break" => Self::Break,
            b"case" => Self::Case,
            b"chan" => Self::Chan,
            b"const" => Self::Const,
            b"continue" => Self::Continue,
            b"default" => Self::Default,
            b"defer" => Self::Defer,
            b"else" => Self::Else,
            b"fallthrough" => Self::Fallthrough,
            b"for" => Self::For,
            b"func" => Self::Func,
            b"go" => Self::Go,
            b"goto" => Self::Goto,
            b"if" => Self::If,
            b"import" => Self::Import,
            b"interface" => Self::Interface,
            b"map" => Self::Map,
            b"package" => Self::Package,
            b"range" => Self::Range,
            b"return" => Self::Return,
            b"select" => Self::Select,
            b"struct" => Self::Struct,
            b"switch" => Self::Switch,
            b"type" => Self::Type,
            b"var" => Self::Var,
            _ => Self::Name,
        }
    }

    /// How tightly a binary operator binds, or 0 for anything else.
    pub(super) fn precedence(self) -> u8 {
        match self {
            Self::LogicalOr => 1,
            Self::LogicalAnd => 2,
            Self::Equal
            | Self::NotEqual
            | Self::Less
            | Self::LessEqual
            | Self::Greater
            | Self::GreaterEqual => 3,
            Self::Plus | Self::Minus | Self::Or | Self::Caret => 4,
            Self::Star
            | Self::Slash
            | Self::Percent
            | Self::ShiftLeft
            | Self::ShiftRight
            | Self::And
            | Self::AndNot => 5,
            _ => 0,
        }
    }

    pub(super) fn is_semicolon(self) -> bool {
        matches!(self, Self::Semicolon | Self::Newline)
    }

    /// Whether a line break after this token ends the statement.
    pub(super) fn ends_statement(self) -> bool {
        matches!(
            self,
            Self::Name
                | Self::Integer
                | Self::Float
                | Self::Imaginary
                | Self::Character
                | Self::Text
                | Self::Break
                | Self::Continue
                | Self::Fallthrough
                | Self::Return
                | Self::Increment
                | Self::Decrement
                | Self::CloseParenthesis
                | Self::CloseBracket
                | Self::CloseBrace
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub start: u32,
    pub end: u32,
    pub(super) line: u32,
    pub kind: Kind,
    /// Whether a comment stands on the lines right above.
    pub(super) is_documented: bool,
    /// Whether a comment ends the line of the token before this one.
    pub(super) is_remarked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Comment {
    pub start: u32,
    pub end: u32,
    /// Where the comment counts as standing, which changes when imports are sorted.
    pub(super) offset: u32,
    pub(super) line: u32,
}

/// Comments with nothing between them, not even an empty line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Group {
    pub(super) first: u32,
    pub(super) end: u32,
}
