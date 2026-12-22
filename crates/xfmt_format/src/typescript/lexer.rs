use memchr::{memchr, memchr2, memchr3, memmem};

use super::{
    pieces::{Kind as Mark, Pieces},
    token::{Comment, Kind, Token, Word},
};
use crate::Unformattable;

static IS_WORD: [bool; 256] = word_bytes();

const fn word_bytes() -> [bool; 256] {
    let mut table = [false; 256];
    let mut byte = 0;
    while byte < 256 {
        let ascii = byte as u8;
        table[byte] = ascii.is_ascii_alphanumeric() || matches!(ascii, b'_' | b'$' | 0x80..);
        byte += 1;
    }
    table
}

/// The bytes that can only start a token, never a space or a comment.
static STARTS_TOKEN: [bool; 256] = token_bytes();

const fn token_bytes() -> [bool; 256] {
    let mut table = [true; 256];
    let others = [
        b' ', b'\n', b'\t', 0x0B, 0x0C, b'\r', b'/', 0xC2, 0xE2, 0xEF,
    ];
    let mut at = 0;
    while at < others.len() {
        table[others[at] as usize] = false;
        at += 1;
    }
    table
}

pub(crate) fn is_word(byte: u8) -> bool {
    IS_WORD[usize::from(byte)]
}

/// Reads one token at a time, because only the parser can tell a regular expression from a
/// division, or JSX text from code.
pub(crate) struct Lexer<'a> {
    pub(crate) source: &'a [u8],
    pub(crate) at: usize,
    pub(crate) token: Token,
    pub(crate) previous_end: u32,
    pub(crate) comments: Vec<Comment>,
    pub(crate) pieces: Pieces,
    pub(crate) error: Option<Unformattable>,
    fuel: usize,
}

/// A place to return to after a guess.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    at: usize,
    token: Token,
    previous_end: u32,
    comments: usize,
    pieces: usize,
}

const START: Token = Token {
    kind: Kind::End,
    word: Word::Other,
    newline: true,
    start: 0,
    end: 0,
};
const TOKENS_PER_BYTE: usize = 4;
const SPARE_TOKENS: usize = 1000;

impl<'a> Lexer<'a> {
    pub(crate) fn new(source: &'a [u8], comments: Vec<Comment>, pieces: Pieces, at: usize) -> Self {
        Self {
            source,
            at,
            token: START,
            previous_end: at as u32,
            comments,
            pieces,
            error: None,
            fuel: source.len() * TOKENS_PER_BYTE + SPARE_TOKENS,
        }
    }

    pub(crate) fn place(&self) -> Place {
        Place {
            at: self.at,
            token: self.token,
            previous_end: self.previous_end,
            comments: self.comments.len(),
            pieces: self.pieces.len(),
        }
    }

    pub(crate) fn go_back(&mut self, place: Place) {
        self.at = place.at;
        self.token = place.token;
        self.previous_end = place.previous_end;
        self.comments.truncate(place.comments);
        self.pieces.truncate(place.pieces);
        self.error = None;
    }

    /// Records the first problem and ends the input, so every loop over tokens stops.
    #[cold]
    pub(crate) fn fail(&mut self, offset: usize, reason: &'static str) {
        if self.error.is_none() {
            self.error = Some(Unformattable { offset, reason });
        }
        self.at = self.source.len();
        self.token = Token {
            kind: Kind::End,
            word: Word::Other,
            newline: true,
            start: self.at as u32,
            end: self.at as u32,
        };
    }

    pub(crate) fn byte(&self, at: usize) -> u8 {
        self.source.get(at).copied().unwrap_or(0)
    }

    /// Leaves the current token behind.
    #[inline]
    fn pass(&mut self) {
        let Token { start, end, .. } = self.token;
        if start < end {
            self.pieces.push(Mark::Token, start, end);
        }
        self.previous_end = end;
    }

    #[inline]
    pub(crate) fn next(&mut self) {
        self.pass();
        self.at += usize::from(self.byte(self.at) == b' ');
        let mut newline = false;
        if !STARTS_TOKEN[usize::from(self.byte(self.at))] {
            newline = self.skip_space();
        }
        let start = self.at;
        let byte = self.byte(start);
        let mut word = Word::Other;
        let kind = if is_word(byte) && !byte.is_ascii_digit() {
            let length = self.word_length(start);
            self.at += length;
            word = Word::of(&self.source[start..], length);
            Kind::Word
        } else {
            self.symbol(start, byte, newline)
        };
        if self.error.is_some() {
            return;
        }
        self.token = Token {
            kind,
            word,
            newline,
            start: start as u32,
            end: self.at as u32,
        };
    }

    #[inline]
    fn word_length(&self, start: usize) -> usize {
        let rest = &self.source[start..];
        rest.iter()
            .position(|&byte| !is_word(byte))
            .unwrap_or(rest.len())
    }

    fn skip_spaces(&mut self) {
        while let Some(chunk) = self.source.get(self.at..).and_then(<[u8]>::first_chunk) {
            let others = u64::from_le_bytes(*chunk) ^ u64::from_le_bytes([b' '; 8]);
            if others != 0 {
                self.at += others.trailing_zeros() as usize / 8;
                return;
            }
            self.at += chunk.len();
        }
        while self.byte(self.at) == b' ' {
            self.at += 1;
        }
    }

    fn skip_space(&mut self) -> bool {
        let mut newline = false;
        loop {
            match self.byte(self.at) {
                b'\n' => {
                    newline = true;
                    self.at += 1;
                    self.skip_spaces();
                }
                b' ' | b'\t' | 0x0B | 0x0C => self.at += 1,
                b'/' => match self.byte(self.at + 1) {
                    b'/' => {
                        let rest = &self.source[self.at..];
                        let length = memchr(b'\n', rest).unwrap_or(rest.len());
                        self.comment(length, false);
                    }
                    b'*' => {
                        let rest = &self.source[self.at..];
                        let Some(length) = memmem::find(&rest[2..], b"*/") else {
                            self.fail(self.at, "a block comment never ends");
                            return true;
                        };
                        newline |= memchr(b'\n', &rest[..length]).is_some();
                        self.comment(length + 4, true);
                    }
                    _ => return newline,
                },
                0xC2 | 0xE2 | 0xEF => match self.wide_space() {
                    Some(0) => return newline,
                    Some(length) => self.at += length,
                    None => return true,
                },
                _ => return newline,
            }
        }
    }

    /// How many bytes of space start here in a byte sequence that is not ASCII.
    #[cold]
    fn wide_space(&mut self) -> Option<usize> {
        let rest = &self.source[self.at..];
        if ["\u{2028}", "\u{2029}"]
            .iter()
            .any(|line| rest.starts_with(line.as_bytes()))
        {
            self.fail(self.at, "an invisible character sits between tokens");
            return None;
        }
        let spaces = ["\u{a0}", "\u{feff}"];
        let found = spaces
            .iter()
            .find(|space| rest.starts_with(space.as_bytes()));
        Some(found.map_or(0, |space| space.len()))
    }

    fn comment(&mut self, length: usize, is_block: bool) {
        let comment = Comment {
            start: self.at as u32,
            end: (self.at + length) as u32,
            is_block,
        };
        self.comments.push(comment);
        self.pieces.comment(comment);
        self.at += length;
    }

    fn symbol(&mut self, start: usize, byte: u8, newline: bool) -> Kind {
        self.fuel = self.fuel.saturating_sub(1);
        if self.fuel == 0 {
            self.fail(
                start,
                "this file is too ambiguous to read in reasonable time",
            );
            return Kind::End;
        }
        let (second, third) = (self.byte(start + 1), self.byte(start + 2));
        let (kind, length) = match byte {
            b'(' => (Kind::OpenParen, 1),
            b')' => (Kind::CloseParen, 1),
            b'[' => (Kind::OpenBracket, 1),
            b']' => (Kind::CloseBracket, 1),
            b'{' => (Kind::OpenBrace, 1),
            b'}' => (Kind::CloseBrace, 1),
            b';' => (Kind::Semicolon, 1),
            b',' => (Kind::Comma, 1),
            b':' => (Kind::Colon, 1),
            b'@' => (Kind::At, 1),
            b'~' => (Kind::Tilde, 1),
            b'>' => (Kind::Greater, 1),
            b'`' => (Kind::Template, 1),
            b'"' | b'\'' => return self.string(start, byte),
            b'0'..=b'9' => return self.number(start),
            b'.' => match (second, third) {
                (b'0'..=b'9', _) => return self.number(start),
                (b'.', b'.') => (Kind::Ellipsis, 3),
                _ => (Kind::Dot, 1),
            },
            b'=' => match (second, third) {
                (b'=', b'=') => (Kind::StrictEqual, 3),
                (b'=', _) => (Kind::Equal, 2),
                (b'>', _) => (Kind::Arrow, 2),
                _ => (Kind::Assign, 1),
            },
            b'!' => match (second, third) {
                (b'=', b'=') => (Kind::StrictNotEqual, 3),
                (b'=', _) => (Kind::NotEqual, 2),
                _ => (Kind::Not, 1),
            },
            b'+' => match second {
                b'+' => (Kind::Increment, 2),
                b'=' => (Kind::PlusAssign, 2),
                _ => (Kind::Plus, 1),
            },
            b'-' => match second {
                b'-' if third == b'>' && newline => {
                    self.fail(start, "an HTML comment is not supported in code");
                    return Kind::End;
                }
                b'-' => (Kind::Decrement, 2),
                b'=' => (Kind::MinusAssign, 2),
                _ => (Kind::Minus, 1),
            },
            b'*' => match (second, third) {
                (b'*', b'=') => (Kind::PowerAssign, 3),
                (b'*', _) => (Kind::Power, 2),
                (b'=', _) => (Kind::StarAssign, 2),
                _ => (Kind::Star, 1),
            },
            b'/' if second == b'=' => (Kind::SlashAssign, 2),
            b'/' => (Kind::Slash, 1),
            b'%' if second == b'=' => (Kind::PercentAssign, 2),
            b'%' => (Kind::Percent, 1),
            b'^' if second == b'=' => (Kind::BitXorAssign, 2),
            b'^' => (Kind::BitXor, 1),
            b'&' => match (second, third) {
                (b'&', b'=') => (Kind::AndAssign, 3),
                (b'&', _) => (Kind::And, 2),
                (b'=', _) => (Kind::BitAndAssign, 2),
                _ => (Kind::BitAnd, 1),
            },
            b'|' => match (second, third) {
                (b'|', b'=') => (Kind::OrAssign, 3),
                (b'|', _) => (Kind::Or, 2),
                (b'=', _) => (Kind::BitOrAssign, 2),
                _ => (Kind::BitOr, 1),
            },
            b'?' => match (second, third) {
                (b'?', b'=') => (Kind::CoalesceAssign, 3),
                (b'?', _) => (Kind::Coalesce, 2),
                (b'.', b'0'..=b'9') => (Kind::Question, 1),
                (b'.', _) => (Kind::OptionalChain, 2),
                _ => (Kind::Question, 1),
            },
            b'<' => match (second, third) {
                (b'!', b'-') if self.byte(start + 3) == b'-' => {
                    self.fail(start, "an HTML comment is not supported in code");
                    return Kind::End;
                }
                (b'<', b'=') => (Kind::ShiftLeftAssign, 3),
                (b'<', _) => (Kind::ShiftLeft, 2),
                (b'=', _) => (Kind::LessEqual, 2),
                _ => (Kind::Less, 1),
            },
            b'#' if is_word(second) => (Kind::Private, 1 + self.word_length(start + 1)),
            0 if start >= self.source.len() => (Kind::End, 0),
            _ => {
                self.fail(start, "this character starts no token");
                return Kind::End;
            }
        };
        self.at = (start + length).min(self.source.len());
        kind
    }

    fn string(&mut self, start: usize, quote: u8) -> Kind {
        let mut at = start + 1;
        while let Some(offset) = self
            .source
            .get(at..)
            .and_then(|rest| memchr3(quote, b'\\', b'\n', rest))
        {
            at += offset;
            match self.source[at] {
                b'\\' => at += 2,
                b'\n' => break,
                _ => {
                    self.at = at + 1;
                    return Kind::String;
                }
            }
        }
        self.fail(start, "a string is missing its closing quote");
        Kind::End
    }

    fn number(&mut self, start: usize) -> Kind {
        let is_prefixed =
            self.source[start] == b'0' && matches!(self.byte(start + 1) | 0x20, b'x' | b'b' | b'o');
        let mut has_dot = is_prefixed;
        let mut at = start;
        loop {
            match self.byte(at) {
                b'.' if !has_dot => has_dot = true,
                b'e' | b'E' if !is_prefixed => {
                    has_dot = true;
                    at += usize::from(matches!(self.byte(at + 1), b'+' | b'-'));
                }
                byte if byte.is_ascii_alphanumeric() || byte == b'_' => {}
                _ => break,
            }
            at += 1;
        }
        self.at = at.min(self.source.len());
        Kind::Number
    }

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
