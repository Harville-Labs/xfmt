#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Newline,
    /// A comment. One that starts with `#` or `//` has the line break after it.
    Comment,
    Name,
    Number,
    OpenQuote,
    CloseQuote,
    /// Text inside quotes or a heredoc.
    Text,
    /// `<<EOF`, with the line break after it.
    OpenHeredoc,
    /// The line that ends a heredoc, with its indentation.
    CloseHeredoc,
    /// `${`
    OpenTemplate,
    /// `%{`
    OpenDirective,
    /// The `}` that ends either.
    CloseTemplate,
    OpenBrace,
    CloseBrace,
    OpenBracket,
    CloseBracket,
    OpenParen,
    CloseParen,
    Dot,
    Comma,
    Colon,
    /// `::`
    Namespace,
    Question,
    Equal,
    Arrow,
    Ellipsis,
    Bang,
    Minus,
    /// `*`, which can also stand for every item of a list.
    Star,
    /// `+`, `/` and `%`
    Arithmetic,
    /// `==`, `&&`, `<` and the like
    Comparison,
}

impl Kind {
    pub fn opens(self) -> bool {
        matches!(
            self,
            Self::OpenBrace
                | Self::OpenBracket
                | Self::OpenParen
                | Self::OpenTemplate
                | Self::OpenDirective
        )
    }

    pub fn closes(self) -> bool {
        matches!(
            self,
            Self::CloseBrace | Self::CloseBracket | Self::CloseParen | Self::CloseTemplate
        )
    }

    /// How many more brackets are open after this token than before it.
    pub(super) fn bracket_change(self) -> i32 {
        i32::from(self.opens()) - i32::from(self.closes())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    pub start: u32,
    pub end: u32,
}

impl Token {
    pub fn start(&self) -> usize {
        self.start as usize
    }

    pub fn text<'a>(&self, source: &'a [u8]) -> &'a [u8] {
        &source[self.start as usize..self.end as usize]
    }
}
