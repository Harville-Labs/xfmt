use memchr::memmem;

use super::words;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// A name, or anything else that stays as it is written.
    Word,
    Number,
    String,
    /// `#fff` or `#id`
    Hash,
    /// `@media`
    At,
    /// `url(...)` without quotes
    Url,
    Comma,
    Colon,
    Semicolon,
    /// `(`, `[` or `{`
    Open,
    Close,
    /// `/`, `*`, `>`, `<=` and other symbols
    Operator,
    /// `!important`
    Bang,
    Comment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Token {
    pub(super) kind: Kind,
    pub(super) start: usize,
    pub(super) end: usize,
    /// Whether whitespace comes before it.
    pub(super) is_spaced: bool,
    /// Whether that whitespace holds a line break.
    pub(super) follows_newline: bool,
}

impl Token {
    pub(super) fn text<'a>(&self, source: &'a [u8]) -> &'a [u8] {
        &source[self.start..self.end]
    }
}

/// Splits CSS into tokens. Text that is not closed ends the tokens early.
#[derive(Debug, Clone, Copy)]
pub(super) struct Lexer<'a> {
    pub(super) source: &'a [u8],
    pub(super) at: usize,
    pub(super) end: usize,
    /// Whether `+1` is one token, as it is outside selectors.
    pub(super) has_signs: bool,
}

pub(super) fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\n' | b'\t' | b'\r' | b'\x0c')
}

pub(super) fn starts_name(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'\\' | b'$' | 0x80..)
}

fn continues_name(byte: u8) -> bool {
    starts_name(byte) || byte.is_ascii_digit() || byte == b'-'
}

/// Returns where the `\` escape at a place ends. The space that ends a code is part of it.
fn escape_end(source: &[u8], start: usize) -> usize {
    let digits = source[start + 1..]
        .iter()
        .take(6)
        .take_while(|byte| byte.is_ascii_hexdigit())
        .count();
    if digits == 0 {
        return start + 2;
    }
    let end = start + 1 + digits;
    end + usize::from(source.get(end).copied().is_some_and(is_space))
}

/// Returns where a name that starts at a place ends.
pub(super) fn name_end(source: &[u8], mut at: usize) -> usize {
    while let Some(&byte) = source.get(at) {
        if byte == b'\\' {
            at = escape_end(source, at);
        } else if continues_name(byte) {
            at += 1;
        } else {
            break;
        }
    }
    at.min(source.len())
}

/// Returns where the string that starts at a place ends, if it is closed.
pub(super) fn string_end(source: &[u8], start: usize) -> Option<usize> {
    let quote = source[start];
    let mut at = start + 1;
    loop {
        match *source.get(at)? {
            b'\\' => at += 2,
            b'\n' => return None,
            byte if byte == quote => return Some(at + 1),
            _ => at += 1,
        }
    }
}

pub(super) fn comment_end(source: &[u8], start: usize) -> Option<usize> {
    memmem::find(&source[start + 2..], b"*/").map(|length| start + 2 + length + 2)
}

impl<'a> Lexer<'a> {
    pub(super) fn new(source: &'a [u8], at: usize, end: usize) -> Self {
        Self {
            source: &source[..end],
            at,
            end,
            has_signs: true,
        }
    }

    pub(super) fn peek_byte(&self, ahead: usize) -> u8 {
        self.source.get(self.at + ahead).copied().unwrap_or(0)
    }

    pub(super) fn next(&mut self) -> Option<Token> {
        let gap = self.at;
        while self.at < self.end && is_space(self.source[self.at]) {
            self.at += 1;
        }
        let start = self.at;
        if start >= self.end {
            return None;
        }
        let kind = self.read(start);
        self.at = self.at.min(self.end);
        Some(Token {
            kind,
            start,
            end: self.at,
            is_spaced: start > gap,
            follows_newline: self.source[gap..start].contains(&b'\n'),
        })
    }

    fn read(&mut self, start: usize) -> Kind {
        let byte = self.source[start];
        match byte {
            b'"' | b'\'' => {
                self.at = string_end(self.source, start).unwrap_or(self.end);
                Kind::String
            }
            b'/' if self.peek_byte(1) == b'*' => {
                self.at = comment_end(self.source, start).unwrap_or(self.end);
                Kind::Comment
            }
            b',' => self.symbol(Kind::Comma),
            b':' => self.symbol(Kind::Colon),
            b';' => self.symbol(Kind::Semicolon),
            b'(' | b'[' | b'{' => self.symbol(Kind::Open),
            b')' | b']' | b'}' => self.symbol(Kind::Close),
            b'#' if continues_name(self.peek_byte(1)) => {
                self.at = name_end(self.source, start + 1);
                Kind::Hash
            }
            b'@' if continues_name(self.peek_byte(1)) => {
                self.at = name_end(self.source, start + 1);
                Kind::At
            }
            b'!' => self.bang(start),
            b'0'..=b'9' | b'.' | b'+' | b'-' if self.starts_number() => {
                self.at = words::number_end(self.source, start);
                Kind::Number
            }
            b'-' if self.peek_byte(1) == b'-' || starts_name(self.peek_byte(1)) => self.name(start),
            _ if starts_name(byte) => self.name(start),
            b'<' | b'>' if self.peek_byte(1) == b'=' => {
                self.at = start + 2;
                Kind::Operator
            }
            _ => self.symbol(Kind::Operator),
        }
    }

    fn symbol(&mut self, kind: Kind) -> Kind {
        self.at += 1;
        kind
    }

    fn starts_number(&self) -> bool {
        let sign = usize::from(matches!(self.peek_byte(0), b'+' | b'-'));
        if sign == 1 && !self.has_signs {
            return false;
        }
        let first = self.peek_byte(sign);
        first.is_ascii_digit() || (first == b'.' && self.peek_byte(sign + 1).is_ascii_digit())
    }

    fn bang(&mut self, start: usize) -> Kind {
        let mut name = start + 1;
        while name < self.end && is_space(self.source[name]) {
            name += 1;
        }
        let end = name_end(self.source, name);
        if end == name {
            return self.symbol(Kind::Operator);
        }
        self.at = end;
        Kind::Bang
    }

    fn name(&mut self, start: usize) -> Kind {
        self.at = name_end(self.source, start);
        let name = &self.source[start..self.at];
        let is_range = self.has_signs && matches!(name, b"u" | b"U") && self.peek_byte(0) == b'+';
        if is_range && (self.peek_byte(1).is_ascii_hexdigit() || self.peek_byte(1) == b'?') {
            let rest = &self.source[self.at + 1..];
            let is_part = |byte: &u8| byte.is_ascii_hexdigit() || matches!(byte, b'?' | b'-');
            self.at += 1 + rest.iter().take_while(|&byte| is_part(byte)).count();
            return Kind::Word;
        }
        if self.peek_byte(0) != b'(' || !name.eq_ignore_ascii_case(b"url") {
            return Kind::Word;
        }
        let mut inside = self.at + 1;
        while inside < self.end && is_space(self.source[inside]) {
            inside += 1;
        }
        if matches!(self.source.get(inside), Some(b'"' | b'\'')) {
            return Kind::Word;
        }
        while let Some(&byte) = self.source.get(inside) {
            inside += if byte == b'\\' { 2 } else { 1 };
            if byte == b')' {
                break;
            }
        }
        self.at = inside;
        Kind::Url
    }
}
