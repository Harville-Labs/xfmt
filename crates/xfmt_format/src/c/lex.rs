use memchr::{memchr, memchr2, memmem};

use super::{
    BYTE_ORDER_MARK, regions,
    token::{Kind, NONE, Role, Token, word},
};
use crate::Unformattable;

const OTHER: u8 = 0;
const SPACE: u8 = 1;
const LETTER: u8 = 2;
const DIGIT: u8 = 3;
const PUNCTUATION: u8 = 4;
const LINE: u8 = 5;

const CONFLICT_MARKERS: [&[u8]; 3] = [b"<<<<<<<", b"=======", b">>>>>>>"];

static CLASS: [u8; 256] = classes();

const fn classes() -> [u8; 256] {
    let mut table = [PUNCTUATION; 256];
    let mut byte = 0;
    while byte < 256 {
        table[byte] = match byte as u8 {
            b' ' | b'\t' | 0x0B | 0x0C => SPACE,
            b'\n' => LINE,
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'$' | 0x80..=0xFF => LETTER,
            b'0'..=b'9' => DIGIT,
            0..=0x20 | 0x7F | b'`' => OTHER,
            _ => PUNCTUATION,
        };
        byte += 1;
    }
    table
}

pub(super) fn is_word(byte: u8) -> bool {
    matches!(CLASS[usize::from(byte)], LETTER | DIGIT)
}

pub(super) fn problem(offset: usize, reason: &'static str) -> Unformattable {
    Unformattable { offset, reason }
}

pub(super) struct Lexer<'a> {
    pub source: &'a [u8],
    pub at: usize,
    /// Where to stop, which is the end of the source or of a directive.
    pub end: usize,
    pub is_cpp: bool,
    pub in_directive: bool,
    pub honours_switches: bool,
    /// For each open conditional, whether an earlier branch is always taken.
    pub conditions: Vec<bool>,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a [u8], is_cpp: bool) -> Self {
        Self {
            source,
            at: if source.starts_with(BYTE_ORDER_MARK) {
                BYTE_ORDER_MARK.len()
            } else {
                0
            },
            end: source.len(),
            is_cpp,
            in_directive: false,
            honours_switches: true,
            conditions: Vec::new(),
        }
    }

    pub fn directive(source: &'a [u8], start: usize, end: usize, is_cpp: bool) -> Self {
        Self {
            at: start,
            end,
            in_directive: true,
            honours_switches: false,
            ..Self::new(source, is_cpp)
        }
    }

    pub fn byte(&self, at: usize) -> u8 {
        if at < self.end { self.source[at] } else { 0 }
    }

    pub fn run(&mut self, tokens: &mut Vec<Token>) -> Result<(), Unformattable> {
        while self.step(tokens)? {}
        Ok(())
    }

    /// Reads one token, or one directive with what it drops. Returns whether any is left.
    pub fn step(&mut self, tokens: &mut Vec<Token>) -> Result<bool, Unformattable> {
        let newlines = self.skip_space();
        let start = self.at;
        if start >= self.end {
            push(tokens, Kind::End, self.end, self.end, newlines);
            return Ok(false);
        }
        let starts_line = newlines > 0 || tokens.is_empty();
        if self.source[start] == b'#' && starts_line && !self.in_directive {
            regions::directive(self, tokens, newlines)?;
            return Ok(true);
        }
        let is_marker = |marker: &[u8]| self.source[start..].starts_with(marker);
        if starts_line && CONFLICT_MARKERS.into_iter().any(is_marker) {
            return Err(problem(start, "a merge conflict is not resolved"));
        }
        let kind = self.token()?;
        push(tokens, kind, start, self.at, newlines);
        if matches!(kind, Kind::LineComment | Kind::BlockComment) && self.honours_switches {
            regions::switched_off(self, tokens)?;
        }
        Ok(true)
    }

    fn skip_space(&mut self) -> u8 {
        let mut newlines = 0u8;
        while self.at < self.end {
            match CLASS[usize::from(self.source[self.at])] {
                SPACE => self.at += 1,
                LINE => {
                    newlines = (newlines + 1).min(2);
                    self.at += 1;
                }
                _ if self.source[self.at] == b'\\' && self.byte(self.at + 1) == b'\n' => {
                    self.at += 2;
                }
                _ => break,
            }
        }
        newlines
    }

    fn token(&mut self) -> Result<Kind, Unformattable> {
        let start = self.at;
        let byte = self.source[start];
        match CLASS[usize::from(byte)] {
            LETTER => self.name(),
            DIGIT => Ok(self.number()),
            PUNCTUATION => match byte {
                b'"' | b'\'' => self.quoted(byte),
                b'/' if self.byte(start + 1) == b'/' => {
                    self.at = self.line_comment_end(start);
                    Ok(Kind::LineComment)
                }
                b'/' if self.byte(start + 1) == b'*' => {
                    let rest = &self.source[start + 2..self.end];
                    let close = memmem::find(rest, b"*/")
                        .ok_or_else(|| problem(start, "a comment is never closed"))?;
                    self.at = start + close + 4;
                    Ok(Kind::BlockComment)
                }
                b'.' if self.byte(start + 1).is_ascii_digit() => Ok(self.number()),
                _ => self.punctuation(byte),
            },
            _ => Err(problem(start, "a character here is not part of C")),
        }
    }

    pub fn line_comment_end(&self, start: usize) -> usize {
        let mut at = start;
        while let Some(offset) = memchr(b'\n', &self.source[at..self.end]) {
            at += offset;
            if self.source[at - 1] != b'\\' {
                return at;
            }
            at += 1;
        }
        self.end
    }

    fn name(&mut self) -> Result<Kind, Unformattable> {
        let start = self.at;
        while self.at < self.end && is_word(self.source[self.at]) {
            self.at += 1;
        }
        let text = &self.source[start..self.at];
        let next = self.byte(self.at);
        if matches!(next, b'"' | b'\'') {
            match text {
                b"R" | b"LR" | b"uR" | b"UR" | b"u8R" if next == b'"' => return self.raw_string(),
                b"L" | b"u" | b"U" | b"u8" => return self.quoted(next),
                _ => {}
            }
        }
        Ok(word(text, self.is_cpp))
    }

    fn number(&mut self) -> Kind {
        let start = self.at;
        let is_hex = matches!(self.byte(start + 1), b'x' | b'X');
        self.at += 1;
        while self.at < self.end {
            let byte = self.source[self.at];
            let is_exponent = match self.source[self.at - 1] {
                b'e' | b'E' => !is_hex,
                b'p' | b'P' => is_hex,
                _ => false,
            };
            let is_part = is_word(byte)
                || byte == b'.'
                || matches!(byte, b'+' | b'-') && is_exponent
                || byte == b'\'' && is_word(self.byte(self.at + 1));
            if !is_part {
                break;
            }
            self.at += 1;
        }
        Kind::Number
    }

    fn quoted(&mut self, quote: u8) -> Result<Kind, Unformattable> {
        let start = self.at;
        while self.source[self.at] != quote {
            self.at += 1;
        }
        self.at += 1;
        while self.at < self.end {
            match self.source[self.at] {
                b'\n' => break,
                b'\\' => self.at += 2,
                byte => {
                    self.at += 1;
                    if byte == quote {
                        self.literal_suffix();
                        let is_string = quote == b'"';
                        return Ok(if is_string { Kind::String } else { Kind::Char });
                    }
                }
            }
        }
        Err(problem(start, "a quote is never closed"))
    }

    /// Reads the name that C++ takes as part of the literal it touches, as in `"text"s`.
    fn literal_suffix(&mut self) {
        while self.is_cpp && is_word(self.byte(self.at)) {
            self.at += 1;
        }
    }

    fn raw_string(&mut self) -> Result<Kind, Unformattable> {
        let start = self.at;
        let error = problem(start, "a raw string is never closed");
        let rest = &self.source[start + 1..self.end];
        let open = memchr2(b'(', b'\n', rest).filter(|&open| rest[open] == b'(' && open <= 16);
        let open = open.ok_or(error)?;
        let close = [b")", &rest[..open], b"\""].concat();
        let end = memmem::find(&rest[open..], &close).ok_or(error)?;
        self.at = start + 1 + open + end + close.len();
        self.literal_suffix();
        Ok(Kind::String)
    }

    fn digraph(&self) -> Unformattable {
        problem(self.at, "digraphs such as `<:` are not supported")
    }

    fn punctuation(&mut self, byte: u8) -> Result<Kind, Unformattable> {
        let (second, third) = (self.byte(self.at + 1), self.byte(self.at + 2));
        let is_scope = third == b':' && !matches!(self.byte(self.at + 3), b':' | b'>');
        let (kind, length) = match (byte, second, third) {
            (b'<' | b'%', b':', _) if byte == b'%' || !is_scope => return Err(self.digraph()),
            (b'<', b'%', _) | (b'%' | b':', b'>', _) => return Err(self.digraph()),
            (b'(', ..) => (Kind::OpenParen, 1),
            (b')', ..) => (Kind::CloseParen, 1),
            (b'[', ..) => (Kind::OpenSquare, 1),
            (b']', ..) => (Kind::CloseSquare, 1),
            (b'{', ..) => (Kind::OpenBrace, 1),
            (b'}', ..) => (Kind::CloseBrace, 1),
            (b';', ..) => (Kind::Semicolon, 1),
            (b',', ..) => (Kind::Comma, 1),
            (b':', b':', _) => (Kind::Scope, 2),
            (b':', ..) => (Kind::Colon, 1),
            (b'?', ..) => (Kind::Question, 1),
            (b'.', b'.', b'.') => (Kind::Ellipsis, 3),
            (b'.', b'*', _) if self.is_cpp => (Kind::PointerToMember, 2),
            (b'.', ..) => (Kind::Dot, 1),
            (b'-', b'>', b'*') if self.is_cpp => (Kind::PointerToMember, 3),
            (b'-', b'>', _) => (Kind::Arrow, 2),
            (b'=' | b'!', b'=', _) => (Kind::Equality, 2),
            (b'=', ..) => (Kind::Equal, 1),
            (b'<', b'=', b'>') if self.is_cpp => (Kind::Spaceship, 3),
            (b'<', b'<', b'=') | (b'>', b'>', b'=') => (Kind::Assign, 3),
            (b'<', b'<', _) => (Kind::ShiftLeft, 2),
            (b'<' | b'>', b'=', _) => (Kind::Relation, 2),
            (b'<', ..) => (Kind::Less, 1),
            (b'>', ..) => (Kind::Greater, 1),
            (b'|', b'|', _) => (Kind::OrOr, 2),
            (b'&', b'&', _) => (Kind::AndAnd, 2),
            (b'+', b'+', _) | (b'-', b'-', _) => (Kind::Increment, 2),
            (b'#', b'#', _) => (Kind::HashHash, 2),
            (b'|' | b'&' | b'^' | b'+' | b'-' | b'*' | b'/' | b'%', b'=', _) => (Kind::Assign, 2),
            (b'|', ..) => (Kind::Or, 1),
            (b'^', ..) => (Kind::Xor, 1),
            (b'&', ..) => (Kind::And, 1),
            (b'+', ..) => (Kind::Plus, 1),
            (b'-', ..) => (Kind::Minus, 1),
            (b'*', ..) => (Kind::Star, 1),
            (b'/', ..) => (Kind::Slash, 1),
            (b'%', ..) => (Kind::Percent, 1),
            (b'!', ..) => (Kind::Not, 1),
            (b'~', ..) => (Kind::Tilde, 1),
            (b'#', ..) => (Kind::Hash, 1),
            (b'@', ..) => return Err(problem(self.at, "Objective-C is not supported yet")),
            _ => return Err(problem(self.at, "a character here is not part of C")),
        };
        self.at += length;
        Ok(kind)
    }
}

pub(super) fn push(tokens: &mut Vec<Token>, kind: Kind, start: usize, end: usize, newlines: u8) {
    tokens.push(Token {
        start: start as u32,
        end: end as u32,
        mate: NONE,
        lines: NONE,
        kind,
        role: Role::Plain,
        newlines,
        space: false,
        must_break: false,
        width: (end - start) as u32,
        offset: 0,
        forced: 0,
    });
}
