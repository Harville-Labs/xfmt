/// The kind of statement a unit is, decided by its first word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Head {
    Expression,
    Decorator,
    Def,
    Class,
    If,
    Elif,
    Else,
    For,
    While,
    With,
    Try,
    Except,
    Finally,
    Match,
    Case,
    TypeAlias,
    Return,
    Raise,
    Assert,
    Del,
    Import,
    From,
    Global,
    Word,
    Async,
}

impl Head {
    pub(crate) fn of(word: &[u8]) -> Self {
        match word {
            b"def" => Self::Def,
            b"class" => Self::Class,
            b"if" => Self::If,
            b"elif" => Self::Elif,
            b"else" => Self::Else,
            b"for" => Self::For,
            b"while" => Self::While,
            b"with" => Self::With,
            b"try" => Self::Try,
            b"except" => Self::Except,
            b"finally" => Self::Finally,
            b"match" => Self::Match,
            b"case" => Self::Case,
            b"type" => Self::TypeAlias,
            b"return" => Self::Return,
            b"raise" => Self::Raise,
            b"assert" => Self::Assert,
            b"del" => Self::Del,
            b"import" => Self::Import,
            b"from" => Self::From,
            b"global" | b"nonlocal" => Self::Global,
            b"pass" | b"break" | b"continue" => Self::Word,
            b"async" => Self::Async,
            _ => Self::Expression,
        }
    }

    pub(crate) fn is_compound(self) -> bool {
        matches!(
            self,
            Self::Def
                | Self::Class
                | Self::If
                | Self::Elif
                | Self::Else
                | Self::For
                | Self::While
                | Self::With
                | Self::Try
                | Self::Except
                | Self::Finally
                | Self::Match
                | Self::Case
        )
    }

    /// Continues the statement before it, as `else` does.
    pub(crate) fn is_clause(self) -> bool {
        matches!(
            self,
            Self::Elif | Self::Else | Self::Except | Self::Finally
        )
    }
}
