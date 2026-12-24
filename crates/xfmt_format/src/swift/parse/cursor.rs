use super::super::{
    operator::classify,
    token::{Kind, Token},
    tree::NONE,
};

/// How many levels a type may be nested while looking ahead.
pub(super) const MAX_LOOK_DEPTH: u32 = 100;

/// A place in the tokens of a file, from which to look ahead for free.
#[derive(Clone, Copy)]
pub(in crate::swift) struct Cursor<'a> {
    pub source: &'a str,
    input: &'a [Token],
    partners: &'a [u32],
    at: usize,
    pub current: Token,
    pub(super) depth: u32,
}

/// Pairs each opening bracket with the one that closes it.
pub(in crate::swift) fn find_partners(input: &[Token], partners: &mut Vec<u32>) {
    partners.clear();
    partners.resize(input.len(), NONE);
    let mut open: Vec<(u32, Kind)> = Vec::new();
    for (index, token) in input.iter().enumerate() {
        match token.kind {
            Kind::LeftParen => open.push((index as u32, Kind::RightParen)),
            Kind::LeftBrace => open.push((index as u32, Kind::RightBrace)),
            Kind::LeftSquare => open.push((index as u32, Kind::RightSquare)),
            Kind::RightParen | Kind::RightBrace | Kind::RightSquare => {
                if let Some((start, _)) = open.pop_if(|(_, close)| *close == token.kind) {
                    partners[start as usize] = index as u32;
                }
            }
            _ => {}
        }
    }
}

impl<'a> Cursor<'a> {
    pub fn new(source: &'a str, input: &'a [Token], partners: &'a [u32]) -> Self {
        Self {
            source,
            input,
            partners,
            at: 0,
            current: input.first().copied().unwrap_or_default(),
            depth: 0,
        }
    }

    pub fn text(&self) -> &'a str {
        self.source
            .get(self.current.start as usize..self.current.end as usize)
            .unwrap_or_default()
    }

    pub fn is(&self, kind: Kind) -> bool {
        self.current.kind == kind
    }

    pub fn is_any(&self, kinds: &[Kind]) -> bool {
        kinds.contains(&self.current.kind)
    }

    /// Whether the token is a kind that has to share a line with the token before it.
    pub fn is_inline(&self, kind: Kind) -> bool {
        self.is(kind) && !self.current.starts_line
    }

    pub fn word(&self) -> &'a str {
        match self.current.kind {
            Kind::Identifier | Kind::Keyword => self.text(),
            _ => "",
        }
    }

    pub fn is_word(&self, word: &str) -> bool {
        self.word() == word
    }

    pub fn is_operator(&self, text: &str) -> bool {
        self.current.kind.is_operator() && self.text() == text
    }

    pub fn has_prefix(&self, prefix: &str) -> bool {
        self.current.kind != Kind::Identifier && self.text().starts_with(prefix)
    }

    fn split(&self, at: usize, start: u32) -> Token {
        let whole = self.input[at];
        let bytes = self.source.as_bytes();
        let (kind, end) = match bytes[start as usize] {
            b'?' => (Kind::PostfixQuestion, start + 1),
            b'!' => (Kind::Exclamation, start + 1),
            _ => (
                classify(bytes, start as usize, whole.end as usize).unwrap_or(Kind::BinaryOperator),
                whole.end,
            ),
        };
        Token {
            start,
            end,
            kind,
            starts_line: false,
            is_spaced: false,
        }
    }

    pub fn advance(&mut self) {
        self.skip_to(self.current.end);
    }

    /// Goes past the first bytes of the current token.
    pub fn advance_prefix(&mut self, length: u32) {
        self.skip_to(self.current.start + length);
    }

    fn skip_to(&mut self, end: u32) {
        if end < self.input[self.at].end {
            self.current = self.split(self.at, end);
        } else if self.at + 1 < self.input.len() {
            self.at += 1;
            self.current = self.input[self.at];
        }
    }

    pub fn peek(&self) -> Token {
        self.after().current
    }

    pub fn after(&self) -> Self {
        let mut next = *self;
        next.advance();
        next
    }

    pub fn peek_is(&self, kind: Kind) -> bool {
        self.peek().kind == kind
    }

    pub fn eat_ahead(&mut self, kind: Kind) -> bool {
        let is = self.is(kind);
        if is {
            self.advance();
        }
        is
    }

    /// Goes past one token, or past a pair of brackets and what they hold.
    pub fn skip_single(&mut self) {
        let partner = self.partners.get(self.at).copied().unwrap_or(NONE);
        if partner != NONE {
            self.at = partner as usize;
            self.current = self.input[self.at];
        }
        self.advance();
    }

    pub fn skip_line(&mut self) {
        while !self.is(Kind::Eof) && !self.current.starts_line {
            self.skip_single();
        }
    }

    pub fn is_argument_label(&self) -> bool {
        match self.current.kind {
            Kind::Identifier | Kind::Wildcard | Kind::Dollar => true,
            Kind::Keyword => self.text() != "inout",
            _ => false,
        }
    }

    pub fn is_module_selector(&self) -> bool {
        self.peek_is(Kind::ColonColon)
            && matches!(
                self.current.kind,
                Kind::Identifier | Kind::Wildcard | Kind::Keyword
            )
    }

    pub(super) fn skip_module_selector(&mut self) {
        while self.is_module_selector() {
            self.advance();
            self.advance();
        }
    }

    pub fn can_have_specifier(&self) -> bool {
        let next = self.after();
        match next.current.kind {
            Kind::At | Kind::LeftParen | Kind::Identifier | Kind::LeftSquare | Kind::Wildcard => {
                true
            }
            Kind::Keyword => matches!(next.text(), "inout" | "Any" | "Self" | "var" | "let"),
            _ => false,
        }
    }

    pub fn is_simple_specifier(&self) -> bool {
        matches!(
            self.word(),
            "inout"
                | "__shared"
                | "__owned"
                | "isolated"
                | "_const"
                | "borrowing"
                | "consuming"
                | "sending"
        )
    }

    pub fn can_parse_nonisolated_specifier(&self) -> bool {
        let mut next = self.after();
        if !next.is_inline(Kind::LeftParen) {
            return true;
        }
        next.advance();
        next.is_word("nonsending")
    }

    pub fn starts_parameter_name(&self, is_closure: bool) -> bool {
        if !self.is_argument_label() {
            return false;
        }
        let next = self.after();
        if next.is(Kind::Colon) {
            return true;
        }
        if next.is_argument_label() {
            let is_specifier = matches!(
                self.word(),
                "isolated"
                    | "some"
                    | "any"
                    | "each"
                    | "repeat"
                    | "__shared"
                    | "__owned"
                    | "_const"
                    | "borrowing"
                    | "consuming"
                    | "sending"
            );
            return !is_specifier || next.peek_is(Kind::Colon);
        }
        !next.is_any(&[Kind::PostfixQuestion, Kind::Exclamation]) && is_closure
    }
}
