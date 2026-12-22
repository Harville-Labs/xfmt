#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    End,
    Word,
    Private,
    Number,
    String,
    Regex,
    Template,
    OpenParen,
    CloseParen,
    OpenBracket,
    CloseBracket,
    OpenBrace,
    CloseBrace,
    Semicolon,
    Comma,
    Dot,
    Ellipsis,
    Question,
    OptionalChain,
    Colon,
    Arrow,
    At,
    Not,
    Tilde,
    Increment,
    Decrement,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Power,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
    ShiftLeft,
    ShiftRight,
    ShiftRightUnsigned,
    Equal,
    NotEqual,
    StrictEqual,
    StrictNotEqual,
    And,
    Or,
    Coalesce,
    BitAnd,
    BitOr,
    BitXor,
    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    PercentAssign,
    PowerAssign,
    ShiftLeftAssign,
    ShiftRightAssign,
    ShiftRightUnsignedAssign,
    AndAssign,
    OrAssign,
    CoalesceAssign,
    BitAndAssign,
    BitOrAssign,
    BitXorAssign,
    In,
    Instanceof,
    Typeof,
    Void,
    Delete,
    As,
    Satisfies,
}

impl Kind {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::OpenParen => "(",
            Self::CloseParen => ")",
            Self::OpenBracket => "[",
            Self::CloseBracket => "]",
            Self::OpenBrace => "{",
            Self::CloseBrace => "}",
            Self::Semicolon => ";",
            Self::Comma => ",",
            Self::Dot => ".",
            Self::Ellipsis => "...",
            Self::Question => "?",
            Self::OptionalChain => "?.",
            Self::Colon => ":",
            Self::Arrow => "=>",
            Self::At => "@",
            Self::Not => "!",
            Self::Tilde => "~",
            Self::Increment => "++",
            Self::Decrement => "--",
            Self::Plus => "+",
            Self::Minus => "-",
            Self::Star => "*",
            Self::Slash => "/",
            Self::Percent => "%",
            Self::Power => "**",
            Self::Less => "<",
            Self::Greater => ">",
            Self::LessEqual => "<=",
            Self::GreaterEqual => ">=",
            Self::ShiftLeft => "<<",
            Self::ShiftRight => ">>",
            Self::ShiftRightUnsigned => ">>>",
            Self::Equal => "==",
            Self::NotEqual => "!=",
            Self::StrictEqual => "===",
            Self::StrictNotEqual => "!==",
            Self::And => "&&",
            Self::Or => "||",
            Self::Coalesce => "??",
            Self::BitAnd => "&",
            Self::BitOr => "|",
            Self::BitXor => "^",
            Self::Assign => "=",
            Self::PlusAssign => "+=",
            Self::MinusAssign => "-=",
            Self::StarAssign => "*=",
            Self::SlashAssign => "/=",
            Self::PercentAssign => "%=",
            Self::PowerAssign => "**=",
            Self::ShiftLeftAssign => "<<=",
            Self::ShiftRightAssign => ">>=",
            Self::ShiftRightUnsignedAssign => ">>>=",
            Self::AndAssign => "&&=",
            Self::OrAssign => "||=",
            Self::CoalesceAssign => "??=",
            Self::BitAndAssign => "&=",
            Self::BitOrAssign => "|=",
            Self::BitXorAssign => "^=",
            Self::In => "in",
            Self::Instanceof => "instanceof",
            Self::Typeof => "typeof",
            Self::Void => "void",
            Self::Delete => "delete",
            Self::As => "as",
            Self::Satisfies => "satisfies",
            _ => "",
        }
    }

    pub(crate) fn is_assignment(self) -> bool {
        (Self::Assign as u8..=Self::BitXorAssign as u8).contains(&(self as u8))
    }

    /// How tightly a binary operator binds, or 0 when it is not one.
    pub(crate) fn precedence(self) -> u8 {
        match self {
            Self::Coalesce => 1,
            Self::Or => 2,
            Self::And => 3,
            Self::BitOr => 4,
            Self::BitXor => 5,
            Self::BitAnd => 6,
            Self::Equal | Self::NotEqual | Self::StrictEqual | Self::StrictNotEqual => 7,
            Self::Less
            | Self::Greater
            | Self::LessEqual
            | Self::GreaterEqual
            | Self::In
            | Self::Instanceof
            | Self::As
            | Self::Satisfies => 8,
            Self::ShiftLeft | Self::ShiftRight | Self::ShiftRightUnsigned => 9,
            Self::Plus | Self::Minus => 10,
            Self::Star | Self::Slash | Self::Percent => 11,
            Self::Power => 12,
            _ => 0,
        }
    }

    pub(crate) fn is_logical(self) -> bool {
        matches!(self, Self::And | Self::Or | Self::Coalesce)
    }

    pub(crate) fn is_equality(self) -> bool {
        self.precedence() == 7
    }

    pub(crate) fn is_shift(self) -> bool {
        self.precedence() == 9
    }

    pub(crate) fn is_multiplicative(self) -> bool {
        self.precedence() == 11
    }

    pub(crate) fn is_bitwise(self) -> bool {
        self.is_shift() || matches!(self, Self::BitAnd | Self::BitOr | Self::BitXor)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Token {
    pub(crate) kind: Kind,
    pub(crate) word: Word,
    /// Whether a line break comes before the token.
    pub(crate) newline: bool,
    pub(crate) start: u32,
    pub(crate) end: u32,
}

/// A comment, in source order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Comment {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) is_block: bool,
}

macro_rules! words {
    ($($name:ident = $text:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(u8)]
        pub(crate) enum Word { Other, $($name,)* }

        const WORDS: &[(&[u8], Word)] = &[$(($text.as_bytes(), Word::$name),)*];
    };
}

words! {
    Abstract = "abstract",
    Accessor = "accessor",
    As = "as",
    Asserts = "asserts",
    Async = "async",
    Await = "await",
    Break = "break",
    Case = "case",
    Catch = "catch",
    Class = "class",
    Const = "const",
    Continue = "continue",
    Debugger = "debugger",
    Declare = "declare",
    Default = "default",
    Delete = "delete",
    Do = "do",
    Else = "else",
    Enum = "enum",
    Export = "export",
    Extends = "extends",
    Finally = "finally",
    For = "for",
    From = "from",
    Function = "function",
    Get = "get",
    Global = "global",
    If = "if",
    Implements = "implements",
    Import = "import",
    In = "in",
    Infer = "infer",
    Instanceof = "instanceof",
    Interface = "interface",
    Is = "is",
    Keyof = "keyof",
    Let = "let",
    Module = "module",
    Namespace = "namespace",
    New = "new",
    Of = "of",
    Out = "out",
    Override = "override",
    Private = "private",
    Protected = "protected",
    Public = "public",
    Readonly = "readonly",
    Return = "return",
    Satisfies = "satisfies",
    Set = "set",
    Static = "static",
    Switch = "switch",
    Throw = "throw",
    Try = "try",
    Type = "type",
    Typeof = "typeof",
    Unique = "unique",
    Using = "using",
    Var = "var",
    Void = "void",
    While = "while",
    With = "with",
    Yield = "yield",
}

const SHORTEST_WORD: usize = 2;
const LONGEST_WORD: usize = 10;
const SLOT_BITS: u32 = 8;
/// Found by trying odd numbers until no two keywords shared a slot.
const SPREAD: u64 = 0x2bb4_a08a_ae92_4089;

static TABLE: [(u128, Word); 1 << SLOT_BITS] = table();

const fn table() -> [(u128, Word); 1 << SLOT_BITS] {
    let mut table = [(0, Word::Other); 1 << SLOT_BITS];
    let mut at = 0;
    while at < WORDS.len() {
        let (text, word) = WORDS[at];
        let mut packed = 0;
        let mut index = text.len();
        while index > 0 {
            index -= 1;
            packed = packed << 8 | text[index] as u128;
        }
        let slot = slot(packed);
        assert!(table[slot].0 == 0, "two keywords share a slot");
        table[slot] = (packed, word);
        at += 1;
    }
    table
}

const fn slot(packed: u128) -> usize {
    let folded = packed as u64 ^ ((packed >> 64) as u64) << 7;
    (folded.wrapping_mul(SPREAD) >> (u64::BITS - SLOT_BITS)) as usize
}

impl Word {
    /// Reads the word that fills the first `length` bytes.
    #[inline]
    pub(crate) fn of(source: &[u8], length: usize) -> Self {
        if !(SHORTEST_WORD..=LONGEST_WORD).contains(&length) || !source[0].is_ascii_lowercase() {
            return Self::Other;
        }
        let packed = match source.first_chunk() {
            Some(chunk) => u128::from_le_bytes(*chunk) & ((1 << (length * 8)) - 1),
            None => source[..length]
                .iter()
                .rev()
                .fold(0, |packed, &byte| packed << 8 | u128::from(byte)),
        };
        let (keyword, word) = TABLE[slot(packed)];
        if keyword == packed { word } else { Self::Other }
    }

    /// Whether the word can never name a variable.
    pub(crate) fn is_reserved(self) -> bool {
        matches!(
            self,
            Self::Break
                | Self::Case
                | Self::Catch
                | Self::Class
                | Self::Const
                | Self::Continue
                | Self::Debugger
                | Self::Default
                | Self::Delete
                | Self::Do
                | Self::Else
                | Self::Enum
                | Self::Export
                | Self::Extends
                | Self::Finally
                | Self::For
                | Self::Function
                | Self::If
                | Self::Import
                | Self::In
                | Self::Instanceof
                | Self::New
                | Self::Return
                | Self::Switch
                | Self::Throw
                | Self::Try
                | Self::Typeof
                | Self::Var
                | Self::Void
                | Self::While
                | Self::With
        )
    }
}
