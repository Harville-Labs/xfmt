use memchr::{memchr, memchr2};

use super::{
    token::{Comment, Kind, MULTILINE, ONE_SPACE, TIGHT, Token, WIDE},
    words,
};
use crate::Unformattable;

/// How many `End` tokens follow the last one, so that looking ahead never runs out.
const PADDING: usize = 4;

pub(super) fn lex(
    source: &[u8],
    tokens: &mut Vec<Token>,
    comments: &mut Vec<Comment>,
) -> Result<(), Unformattable> {
    tokens.clear();
    comments.clear();
    let mut lexer = Lexer {
        source,
        is_ascii: source.is_ascii(),
        at: 0,
        previous: 0,
        lines: 0,
        tokens,
        comments,
    };
    if source.starts_with(b"#!") {
        let line = memchr(b'\n', source).unwrap_or(source.len());
        let next = source[2..].iter().find(|byte| !byte.is_ascii_whitespace());
        if next != Some(&b'[') {
            lexer.comment(line, false);
        }
    }
    lexer.run()
}

struct Lexer<'a> {
    source: &'a [u8],
    is_ascii: bool,
    at: usize,
    /// Where the previous token or comment ended.
    previous: usize,
    lines: u8,
    tokens: &'a mut Vec<Token>,
    comments: &'a mut Vec<Comment>,
}

impl Lexer<'_> {
    fn byte(&self, at: usize) -> u8 {
        self.source.get(at).copied().unwrap_or(0)
    }

    fn run(&mut self) -> Result<(), Unformattable> {
        while let Some(&byte) = self.source.get(self.at) {
            match byte {
                b' ' => self.at += 1,
                b'\n' => {
                    self.at += 1;
                    self.lines = self.lines.saturating_add(1);
                    self.skip_spaces();
                }
                b'\t' | b'\x0b' | b'\x0c' => self.at += 1,
                b'a'..=b'z' | b'A'..=b'Z' | b'_' | 0x80.. => self.word()?,
                b'0'..=b'9' => self.number(),
                b'"' => self.string(self.at)?,
                b'\'' => self.quote()?,
                b'/' if matches!(self.byte(self.at + 1), b'/' | b'*') => self.slash()?,
                _ => {
                    let (kind, length) = self.punctuation(byte);
                    if length == 0 {
                        return Err(self.problem("this character is not part of Rust"));
                    }
                    self.push(kind, self.at + length, 0);
                }
            }
        }
        for _ in 0..PADDING {
            self.push(Kind::End, self.source.len(), 0);
        }
        Ok(())
    }

    fn problem(&self, reason: &'static str) -> Unformattable {
        Unformattable {
            offset: self.at,
            reason,
        }
    }

    fn skip_spaces(&mut self) {
        const SPACES: u64 = u64::from_le_bytes([b' '; 8]);
        while let Some(chunk) = self.source[self.at..].first_chunk() {
            let others = u64::from_le_bytes(*chunk) ^ SPACES;
            if others != 0 {
                self.at += others.trailing_zeros() as usize / 8;
                return;
            }
            self.at += 8;
        }
        while self.byte(self.at) == b' ' {
            self.at += 1;
        }
    }

    #[inline]
    fn push(&mut self, kind: Kind, end: usize, flags: u8) {
        let width = self.at - self.previous;
        let is_space = width == 1 && self.byte(self.previous) == b' ';
        let gap = (TIGHT * u8::from(width == 0)) | (ONE_SPACE * u8::from(is_space));
        self.tokens.push(Token {
            start: self.at as u32,
            end: end as u32,
            column: 0,
            misplaced: 0,
            comments: self.comments.len() as u32,
            kind,
            flags: gap | flags,
            lines: self.lines,
        });
        self.at = end;
        self.previous = end;
        self.lines = 0;
    }

    fn comment(&mut self, end: usize, is_block: bool) {
        let trimmed = self.source[self.at..end].trim_ascii_end().len();
        self.comments.push(Comment {
            start: self.at as u32,
            end: (self.at + trimmed) as u32,
            lines: self.lines,
            is_block,
        });
        self.at = end;
        self.previous = end;
        self.lines = 0;
    }

    fn word(&mut self) -> Result<(), Unformattable> {
        let start = self.at;
        let (end, kind) = words::word(self.source, start);
        if end - start <= 2 && matches!(self.byte(end), b'"' | b'\'' | b'#') {
            let next = self.byte(end);
            match &self.source[start..end] {
                b"r" | b"br" | b"cr" if self.is_raw_string(end) => return self.raw_string(end),
                b"r" if next == b'#' && words::is_word(self.byte(end + 1)) => {
                    let (end, _) = words::word(self.source, end + 1);
                    self.push_wide(Kind::Name, end);
                    return Ok(());
                }
                b"b" | b"c" if next == b'"' => return self.string(end),
                b"b" if next == b'\'' => {
                    let end = self.character_end(end).ok_or_else(|| self.unterminated())?;
                    self.push(Kind::Character, end, 0);
                    return Ok(());
                }
                _ => {}
            }
        }
        self.push_wide(kind, end);
        Ok(())
    }

    #[inline]
    fn push_wide(&mut self, kind: Kind, end: usize) {
        let is_wide = !self.is_ascii && !self.source[self.at..end].is_ascii();
        self.push(kind, end, if is_wide { WIDE } else { 0 });
    }

    fn unterminated(&self) -> Unformattable {
        self.problem("this string or comment never ends")
    }

    fn is_raw_string(&self, at: usize) -> bool {
        let hashes = self.source[at..]
            .iter()
            .take_while(|&&byte| byte == b'#')
            .count();
        self.byte(at + hashes) == b'"'
    }

    fn raw_string(&mut self, at: usize) -> Result<(), Unformattable> {
        let hashes = self.source[at..]
            .iter()
            .take_while(|&&byte| byte == b'#')
            .count();
        let mut end = at + hashes + 1;
        loop {
            let quote = memchr(b'"', &self.source[end..]).ok_or_else(|| self.unterminated())?;
            end += quote + 1;
            let close = self.source[end..].iter().take(hashes);
            if close.take_while(|&&byte| byte == b'#').count() == hashes {
                self.push_text(end + hashes);
                return Ok(());
            }
        }
    }

    fn string(&mut self, quote: usize) -> Result<(), Unformattable> {
        let mut end = quote + 1;
        loop {
            let rest = self.source.get(end..).unwrap_or_default();
            let found = memchr2(b'"', b'\\', rest).ok_or_else(|| self.unterminated())?;
            end += found + 1;
            if self.source[end - 1] == b'"' {
                self.push_text(end);
                return Ok(());
            }
            end += 1;
        }
    }

    fn push_text(&mut self, end: usize) {
        let text = &self.source[self.at..end];
        let mut flags = if self.is_ascii || text.is_ascii() {
            0
        } else {
            WIDE
        };
        if memchr(b'\n', text).is_some() {
            flags |= MULTILINE;
        }
        self.push(Kind::Text, end, flags);
    }

    fn quote(&mut self) -> Result<(), Unformattable> {
        if let Some(end) = self.character_end(self.at) {
            self.push_wide(Kind::Character, end);
            return Ok(());
        }
        let mut start = self.at + 1;
        if self.source[start..].starts_with(b"r#") {
            start += 2;
        }
        if !words::is_word(self.byte(start)) {
            return Err(self.unterminated());
        }
        let (end, _) = words::word(self.source, start);
        self.push_wide(Kind::Lifetime, end);
        Ok(())
    }

    /// Returns where the character literal at `quote` ends, or `None` for a lifetime.
    fn character_end(&self, quote: usize) -> Option<usize> {
        let first = self.byte(quote + 1);
        if first == b'\\' {
            let from = quote + 3;
            let line = self.source.get(from..)?;
            let end = memchr2(b'\'', b'\n', line)?;
            return (line[end] == b'\'').then_some(from + end + 1);
        }
        let length = match first {
            0..=0x7f => 1,
            0x80..=0xdf => 2,
            0xe0..=0xef => 3,
            _ => 4,
        };
        let end = quote + 1 + length;
        if self.byte(end) == b'\'' && (first != b'\'') {
            return Some(end + 1);
        }
        let line = self.source.get(end..)?;
        let is_word = first < 0x80;
        if is_word {
            return None;
        }
        let end_quote = line.iter().take(16).position(|&byte| byte == b'\'')?;
        let between = &line[..end_quote];
        between
            .iter()
            .all(|&byte| byte >= 0x80)
            .then_some(end + end_quote + 1)
    }

    fn number(&mut self) {
        let follows_dot = self
            .tokens
            .last()
            .is_some_and(|token| token.kind == Kind::Dot);
        let skip_word = |mut at: usize| {
            while words::is_word(self.byte(at)) {
                at += 1;
            }
            at
        };
        let mut end = skip_word(self.at);
        let is_decimal =
            !(self.byte(self.at) == b'0' && matches!(self.byte(self.at + 1), b'x' | b'o' | b'b'));
        if !follows_dot && is_decimal {
            let has_sign = |end: usize| {
                matches!(self.source[end - 1], b'e' | b'E')
                    && matches!(self.byte(end), b'+' | b'-')
                    && self.byte(end + 1).is_ascii_digit()
            };
            if has_sign(end) {
                end = skip_word(end + 1);
            } else if self.byte(end) == b'.' {
                let next = self.byte(end + 1);
                if next.is_ascii_digit() {
                    end = skip_word(end + 1);
                    if has_sign(end) {
                        end = skip_word(end + 1);
                    }
                } else if next != b'.' && !words::is_word(next) {
                    end += 1;
                }
            }
        }
        self.push(Kind::Number, end, 0);
    }

    fn slash(&mut self) -> Result<(), Unformattable> {
        let rest = &self.source[self.at..];
        if rest[1] == b'/' {
            let end = self.at + memchr(b'\n', rest).unwrap_or(rest.len());
            match rest.get(2) {
                Some(b'/') if rest.get(3) != Some(&b'/') => self.document(Kind::OuterDoc, end),
                Some(b'!') => self.document(Kind::InnerDoc, end),
                _ => self.comment(end, false),
            }
            return Ok(());
        }
        let mut depth = 1;
        let mut at = 2;
        while depth > 0 {
            let found = memchr2(b'*', b'/', &rest[at..]).ok_or_else(|| self.unterminated())?;
            at += found + 1;
            match (rest[at - 1], rest.get(at)) {
                (b'*', Some(b'/')) => {
                    depth -= 1;
                    at += 1;
                }
                (b'/', Some(b'*')) => {
                    depth += 1;
                    at += 1;
                }
                _ => {}
            }
        }
        let end = self.at + at;
        match (rest[2], rest.get(3)) {
            (b'!', _) => self.document(Kind::InnerDoc, end),
            (b'*', Some(third)) if !matches!(third, b'*' | b'/') => {
                self.document(Kind::OuterDoc, end);
            }
            _ => self.comment(end, true),
        }
        Ok(())
    }

    fn document(&mut self, kind: Kind, end: usize) {
        let is_multiline = memchr(b'\n', &self.source[self.at..end]).is_some();
        self.push(kind, end, if is_multiline { MULTILINE } else { 0 });
    }

    fn punctuation(&self, first: u8) -> (Kind, usize) {
        let second = self.byte(self.at + 1);
        let with_equals = |alone: Kind, assigns: Kind| {
            if second == b'=' {
                (assigns, 2)
            } else {
                (alone, 1)
            }
        };
        match first {
            b'(' => (Kind::OpenParen, 1),
            b')' => (Kind::CloseParen, 1),
            b'[' => (Kind::OpenBracket, 1),
            b']' => (Kind::CloseBracket, 1),
            b'{' => (Kind::OpenBrace, 1),
            b'}' => (Kind::CloseBrace, 1),
            b';' => (Kind::Semi, 1),
            b',' => (Kind::Comma, 1),
            b'.' if second == b'.' => match self.byte(self.at + 2) {
                b'.' => (Kind::DotDotDot, 3),
                b'=' => (Kind::DotDotEq, 3),
                _ => (Kind::DotDot, 2),
            },
            b'.' => (Kind::Dot, 1),
            b':' if second == b':' => (Kind::PathSep, 2),
            b':' => (Kind::Colon, 1),
            b'#' => (Kind::Pound, 1),
            b'$' => (Kind::Dollar, 1),
            b'?' => (Kind::Question, 1),
            b'@' => (Kind::At, 1),
            b'~' => (Kind::Tilde, 1),
            b'=' if second == b'>' => (Kind::FatArrow, 2),
            b'=' => with_equals(Kind::Eq, Kind::EqEq),
            b'!' => with_equals(Kind::Not, Kind::NotEq),
            b'<' => (Kind::Lt, 1),
            b'>' => (Kind::Gt, 1),
            b'&' if second == b'&' => (Kind::AndAnd, 2),
            b'&' => with_equals(Kind::And, Kind::AndEq),
            b'|' if second == b'|' => (Kind::OrOr, 2),
            b'|' => with_equals(Kind::Or, Kind::OrEq),
            b'+' => with_equals(Kind::Plus, Kind::PlusEq),
            b'-' if second == b'>' => (Kind::Arrow, 2),
            b'-' => with_equals(Kind::Minus, Kind::MinusEq),
            b'*' => with_equals(Kind::Star, Kind::StarEq),
            b'/' => with_equals(Kind::Slash, Kind::SlashEq),
            b'%' => with_equals(Kind::Percent, Kind::PercentEq),
            b'^' => with_equals(Kind::Caret, Kind::CaretEq),
            _ => (Kind::End, 0),
        }
    }
}
