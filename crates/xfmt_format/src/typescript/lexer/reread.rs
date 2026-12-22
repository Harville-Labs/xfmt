use memchr::{memchr, memchr2, memchr3};

use super::{
    super::{
        pieces::Kind as Mark,
        token::{Kind, Token, Word},
    },
    Lexer, is_word,
};

impl Lexer<'_> {
    /// Rereads the current `/` or `/=` as the start of a regular expression.
    pub(crate) fn reread_as_regex(&mut self) {
        let start = self.token.start as usize;
        let mut in_class = false;
        let mut at = start + 1;
        loop {
            match self.byte(at) {
                b'\n' => return self.fail(start, "a regular expression never ends"),
                0 if at >= self.source.len() => {
                    return self.fail(start, "a regular expression never ends");
                }
                b'\\' => at += 1,
                b'[' => in_class = true,
                b']' => in_class = false,
                b'/' if !in_class => break,
                _ => {}
            }
            at += 1;
        }
        self.at = at + 1;
        self.at += self.word_length(self.at);
        self.token.kind = Kind::Regex;
        self.token.end = self.at as u32;
    }

    /// Extends the current `>` to the longest operator that starts with it.
    pub(crate) fn reread_greater(&mut self) {
        let rest = &self.source[self.token.start as usize..];
        let operators = [
            Kind::ShiftRightUnsignedAssign,
            Kind::ShiftRightUnsigned,
            Kind::ShiftRightAssign,
            Kind::ShiftRight,
            Kind::GreaterEqual,
        ];
        let found = operators
            .into_iter()
            .find(|kind| rest.starts_with(kind.text().as_bytes()));
        if let Some(kind) = found {
            self.shape_token(kind, kind.text().len());
        }
    }

    /// Splits the current `<<` so its first `<` can open type arguments.
    pub(crate) fn reread_less(&mut self) {
        self.shape_token(Kind::Less, 1);
    }

    fn shape_token(&mut self, kind: Kind, length: usize) {
        self.token.kind = kind;
        self.at = self.token.start as usize + length;
        self.token.end = self.at as u32;
    }

    /// Finds the end of the template text that starts here. Returns whether the template goes on
    /// with an expression.
    pub(crate) fn template_text(&mut self, from: usize) -> bool {
        let mut at = from;
        while let Some(offset) = self
            .source
            .get(at..)
            .and_then(|rest| memchr3(b'`', b'\\', b'$', rest))
        {
            at += offset;
            match self.source[at] {
                b'\\' => at += 2,
                b'`' => {
                    self.at = at;
                    return false;
                }
                _ if self.byte(at + 1) == b'{' => {
                    self.at = at;
                    return true;
                }
                _ => at += 1,
            }
        }
        self.fail(from.saturating_sub(1), "a template string never ends");
        false
    }

    /// Finds the end of the JSX text after the current bracket, and leaves both behind.
    pub(crate) fn jsx_text(&mut self) -> bool {
        let rest = &self.source[self.at..];
        match memchr2(b'<', b'{', rest) {
            Some(length) => {
                self.at += length;
                let end = self.at as u32;
                self.pieces.push(Mark::Text, self.token.start, end);
                (self.token.start, self.token.end) = (end, end);
                true
            }
            None => {
                self.fail(self.at, "a JSX element is never closed");
                false
            }
        }
    }

    /// Extends the current word to a whole JSX name, such as `aria-label` or `a:b`.
    pub(crate) fn reread_as_jsx_name(&mut self) {
        while self.byte(self.at) == b'-' || is_word(self.byte(self.at)) {
            self.at += 1;
        }
        self.token.word = Word::Other;
        self.token.end = self.at as u32;
    }

    /// Reads what follows `=` in a JSX attribute, where a string has no escapes.
    pub(crate) fn next_in_attribute(&mut self) {
        self.pass();
        let newline = self.skip_space();
        let start = self.at;
        let quote = self.byte(start);
        if !matches!(quote, b'"' | b'\'') {
            self.token.start = self.token.end;
            self.next();
            return;
        }
        let Some(length) = memchr(quote, &self.source[start + 1..]) else {
            return self.fail(start, "a string is missing its closing quote");
        };
        self.at = start + length + 2;
        self.token = Token {
            kind: Kind::String,
            word: Word::Other,
            newline,
            start: start as u32,
            end: self.at as u32,
        };
    }
}
