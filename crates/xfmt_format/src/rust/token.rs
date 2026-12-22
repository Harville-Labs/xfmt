#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Kind {
    Name,
    Lifetime,
    Number,
    Text,
    Character,
    OuterDoc,
    InnerDoc,
    As,
    Async,
    Await,
    Break,
    Const,
    Continue,
    Crate,
    Dyn,
    Else,
    Enum,
    Extern,
    Fn,
    For,
    If,
    Impl,
    In,
    Let,
    Loop,
    Match,
    Mod,
    Move,
    Mut,
    Pub,
    Ref,
    Return,
    SelfValue,
    SelfType,
    Static,
    Struct,
    Super,
    Trait,
    Boolean,
    Type,
    Unsafe,
    Use,
    Where,
    While,
    Underscore,
    OpenParen,
    CloseParen,
    OpenBracket,
    CloseBracket,
    OpenBrace,
    CloseBrace,
    Semi,
    Comma,
    Dot,
    DotDot,
    DotDotDot,
    DotDotEq,
    Colon,
    PathSep,
    Arrow,
    FatArrow,
    Pound,
    Dollar,
    Question,
    At,
    Tilde,
    Eq,
    EqEq,
    NotEq,
    Lt,
    Gt,
    AndAnd,
    OrOr,
    Not,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    And,
    Or,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    CaretEq,
    AndEq,
    OrEq,
    End,
}

impl Kind {
    pub(super) fn is_open(self) -> bool {
        matches!(self, Kind::OpenParen | Kind::OpenBracket | Kind::OpenBrace)
    }

    pub(super) fn is_close(self) -> bool {
        matches!(
            self,
            Kind::CloseParen | Kind::CloseBracket | Kind::CloseBrace
        )
    }

    pub(super) fn is_doc(self) -> bool {
        matches!(self, Kind::OuterDoc | Kind::InnerDoc)
    }

    /// Whether the token joins with a neighbouring word when nothing separates them.
    pub(super) fn is_word(self) -> bool {
        self as u8 <= Kind::Underscore as u8 && !self.is_doc()
    }

    pub(super) fn is_keyword(self) -> bool {
        self as u8 >= Kind::As as u8 && self as u8 <= Kind::Underscore as u8
    }
}

/// Nothing separates the token from the one before it.
pub(super) const TIGHT: u8 = 1;
/// One space, and nothing else, separates the token from the one before it.
pub(super) const ONE_SPACE: u8 = 2;
/// The token takes a space before it when its statement is on one line.
pub(super) const SPACE: u8 = 4;
/// The one-line form leaves the token out.
pub(super) const DROPPED: u8 = 8;
/// The space before the token is kept as it was written.
pub(super) const RAW: u8 = 16;
/// The token spans lines.
pub(super) const MULTILINE: u8 = 32;
/// The token has characters outside ASCII.
pub(super) const WIDE: u8 = 64;

#[derive(Debug, Clone, Copy)]
pub(super) struct Token {
    pub(super) start: u32,
    pub(super) end: u32,
    /// The column after the token when everything before it is on one line.
    pub(super) column: u32,
    /// How many tokens so far do not have the spacing they should have.
    pub(super) misplaced: u32,
    /// How many comments come before the token in the file.
    pub(super) comments: u32,
    pub(super) kind: Kind,
    pub(super) flags: u8,
    /// Line breaks since the previous token or comment, counting at most 255.
    pub(super) lines: u8,
}

impl Token {
    pub(super) fn has(self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    /// Whether the token is not where the one-line form puts it.
    pub(super) fn is_misplaced(self) -> bool {
        let gap = if self.has(SPACE) { ONE_SPACE } else { TIGHT };
        self.has(DROPPED) || !self.has(gap | RAW)
    }

    pub(super) fn text(self, source: &[u8]) -> &[u8] {
        &source[self.start as usize..self.end as usize]
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Comment {
    pub(super) start: u32,
    pub(super) end: u32,
    /// Line breaks since the previous token or comment, counting at most 255.
    pub(super) lines: u8,
    pub(super) is_block: bool,
}

impl Comment {
    pub(super) fn text(self, source: &[u8]) -> &[u8] {
        &source[self.start as usize..self.end as usize]
    }
}
