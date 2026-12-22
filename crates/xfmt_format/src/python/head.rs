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
        matches!(self, Self::Elif | Self::Else | Self::Except | Self::Finally)
    }
}
