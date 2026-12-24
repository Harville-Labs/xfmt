#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Eof,
    Shebang,
    Identifier,
    Dollar,
    Wildcard,
    Keyword,
    Integer,
    Float,
    String,
    MultilineString,
    Regex,
    BinaryOperator,
    PrefixOperator,
    PostfixOperator,
    Equal,
    PrefixAmpersand,
    Arrow,
    Period,
    PostfixQuestion,
    InfixQuestion,
    Exclamation,
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    LeftSquare,
    RightSquare,
    Comma,
    Colon,
    ColonColon,
    Semicolon,
    At,
    Pound,
    Backslash,
    PoundIf,
    PoundElse,
    PoundElseif,
    PoundEndif,
    PoundAvailable,
    PoundUnavailable,
    PoundSourceLocation,
}

impl Kind {
    pub fn is_operator(self) -> bool {
        matches!(
            self,
            Self::BinaryOperator | Self::PrefixOperator | Self::PostfixOperator
        )
    }

    pub fn is_clause_end(self) -> bool {
        matches!(self, Self::PoundElse | Self::PoundElseif | Self::PoundEndif)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Token {
    pub start: u32,
    pub end: u32,
    pub kind: Kind,
    /// A line break comes between it and the token before it.
    pub starts_line: bool,
    /// White space or a comment comes between it and the token before it.
    pub is_spaced: bool,
}

impl Token {
    pub fn text(self, source: &str) -> &str {
        source
            .get(self.start as usize..self.end as usize)
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceKind {
    Newlines,
    Spaces,
    Tabs,
    Line,
    DocLine,
    Block,
    DocBlock,
    ByteOrderMark,
    Other,
}

/// One run of blanks or one comment between two tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    pub kind: PieceKind,
    pub start: u32,
    pub end: u32,
}

impl Piece {
    pub fn count(self) -> usize {
        (self.end - self.start) as usize
    }

    pub fn is_blank(self) -> bool {
        matches!(self.kind, PieceKind::Spaces | PieceKind::Tabs)
    }

    pub fn is_comment(self) -> bool {
        matches!(
            self.kind,
            PieceKind::Line | PieceKind::DocLine | PieceKind::Block | PieceKind::DocBlock
        )
    }

    pub fn text(self, source: &str) -> &str {
        source
            .get(self.start as usize..self.end as usize)
            .unwrap_or_default()
    }
}

pub fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "Any"
            | "as"
            | "associatedtype"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "continue"
            | "default"
            | "defer"
            | "deinit"
            | "do"
            | "else"
            | "enum"
            | "extension"
            | "fallthrough"
            | "false"
            | "fileprivate"
            | "for"
            | "func"
            | "guard"
            | "if"
            | "import"
            | "in"
            | "init"
            | "inout"
            | "internal"
            | "is"
            | "let"
            | "nil"
            | "operator"
            | "precedencegroup"
            | "private"
            | "protocol"
            | "public"
            | "repeat"
            | "rethrows"
            | "return"
            | "self"
            | "Self"
            | "static"
            | "struct"
            | "subscript"
            | "super"
            | "switch"
            | "throw"
            | "throws"
            | "true"
            | "try"
            | "typealias"
            | "var"
            | "where"
            | "while"
    )
}
