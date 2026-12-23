/// What a token is for. Quotes, expansions and arithmetic stay inside a `Word`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A word, or the part of one before or after a `$(...)`.
    Word,
    /// `((...))`, or the head of a `for ((...))`.
    Arithmetic,
    /// `$((...))`.
    ArithmeticExpansion,
    Comment,
    /// The operator with its file descriptor, such as `2>`.
    Redirect,
    /// The operator that announces a here-document.
    HeredocRedirect,
    /// The lines of a here-document and the word that ends them.
    HeredocBody,
    And,
    Or,
    Pipe,
    /// `&` at the end of a command.
    Background,
    Not,
    If,
    Then,
    Elif,
    Else,
    Fi,
    For,
    Select,
    While,
    Until,
    Do,
    Done,
    Case,
    In,
    /// The optional `(` before a pattern.
    PatternOpen,
    PatternOr,
    PatternClose,
    /// `;;`, `;&` or `;;&`. It is empty where the last branch leaves it out.
    BranchEnd,
    Esac,
    Function,
    /// The `()` after the name of a function.
    Parentheses,
    BraceOpen,
    BraceClose,
    SubshellOpen,
    SubshellClose,
    /// `$(`, `<(`, `>(` or a backquote.
    SubstitutionOpen,
    SubstitutionClose,
    ArrayOpen,
    ArrayClose,
    TestOpen,
    TestClose,
    TestParenthesisOpen,
    TestParenthesisClose,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub kind: Kind,
    /// Line breaks in front of the token, up to two.
    pub(super) lines: u8,
    pub(super) flags: u8,
}

impl Token {
    /// It is the first of a command, or of a branch of a `case`.
    pub(super) const STARTS: u8 = 1;
    /// Nothing separates it from the token before.
    pub(super) const GLUED: u8 = 2;
    /// A backslash at the end of the line before continues the command.
    pub(super) const CONTINUES: u8 = 4;
    /// What it opens has to be laid out over several lines.
    pub(super) const BROKEN: u8 = 8;
    pub(super) const MULTILINE: u8 = 16;
    /// What it opens holds several commands on one line, which may stay there if they fit.
    pub(super) const CROWDED: u8 = 32;
    /// It is a comment about the keyword below it, not about the commands above.
    pub(super) const DEDENTED: u8 = 64;

    pub fn text<'a>(&self, source: &'a [u8]) -> &'a [u8] {
        &source[self.start()..self.end()]
    }

    pub fn start(&self) -> usize {
        self.start as usize
    }

    pub fn end(&self) -> usize {
        self.end as usize
    }

    pub fn starts_command(&self) -> bool {
        self.has(Self::STARTS)
    }

    pub fn is_glued(&self) -> bool {
        self.has(Self::GLUED)
    }

    pub(super) fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    pub(super) fn is_on_new_line(&self) -> bool {
        self.lines > 0 || self.has(Self::CONTINUES)
    }
}
