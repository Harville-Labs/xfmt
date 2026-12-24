use super::{
    operator, regex,
    token::{Kind, Token, is_keyword},
    trivia,
};
use crate::Unformattable;

/// How deep interpolations may hold strings that hold interpolations.
const MAX_INTERPOLATIONS: usize = 32;

pub(super) fn refuse<T>(offset: usize, reason: &'static str) -> Result<T, Unformattable> {
    Err(Unformattable { offset, reason })
}

/// Splits a file into tokens. A string literal is one token, with what it interpolates.
pub fn lex(source: &str, tokens: &mut Vec<Token>) -> Result<(), Unformattable> {
    tokens.clear();
    let mut lexer = Lexer {
        source,
        bytes: source.as_bytes(),
        at: 0,
        previous: None,
        depth: 0,
    };
    loop {
        let token = lexer.next()?;
        tokens.push(token);
        if token.kind == Kind::Eof {
            return Ok(());
        }
    }
}

struct Lexer<'a> {
    source: &'a str,
    bytes: &'a [u8],
    at: usize,
    previous: Option<Token>,
    depth: usize,
}

impl Lexer<'_> {
    fn byte(&self, ahead: usize) -> u8 {
        self.bytes.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn next(&mut self) -> Result<Token, Unformattable> {
        let gap = trivia::skip(self.source, self.at)?;
        let is_spaced = gap.end > self.at;
        self.at = gap.end;
        let start = self.at;
        let kind = if start == 0 && self.bytes.starts_with(b"#!") {
            self.at = trivia::line_end(self.bytes, start);
            Kind::Shebang
        } else {
            self.token()?
        };
        let token = Token {
            start: start as u32,
            end: self.at as u32,
            kind,
            starts_line: gap.has_newline || start == 0,
            is_spaced,
        };
        self.previous = Some(token);
        Ok(token)
    }

    fn token(&mut self) -> Result<Kind, Unformattable> {
        if self.at >= self.bytes.len() {
            return Ok(Kind::Eof);
        }
        let single = match self.byte(0) {
            b'(' => Kind::LeftParen,
            b')' => Kind::RightParen,
            b'{' => Kind::LeftBrace,
            b'}' => Kind::RightBrace,
            b'[' => Kind::LeftSquare,
            b']' => Kind::RightSquare,
            b',' => Kind::Comma,
            b';' => Kind::Semicolon,
            b'@' => Kind::At,
            b'\\' => Kind::Backslash,
            b':' if self.byte(1) == b':' => {
                self.at += 2;
                return Ok(Kind::ColonColon);
            }
            b':' => Kind::Colon,
            b'#' => return self.pound(),
            b'"' => return self.string(0),
            b'`' => return self.escaped_identifier(),
            b'0'..=b'9' => return Ok(self.number()),
            b'$' => return Ok(self.dollar()),
            b'!' if operator::is_left_bound(self.bytes, self.at) => Kind::Exclamation,
            b'?' if operator::is_left_bound(self.bytes, self.at) => Kind::PostfixQuestion,
            byte if byte.is_ascii_alphabetic() || byte == b'_' => return Ok(self.word()),
            _ => return self.symbol(),
        };
        self.at += 1;
        Ok(single)
    }

    fn word(&mut self) -> Kind {
        let start = self.at;
        self.at = operator::identifier_end(self.source, start);
        match &self.source[start..self.at] {
            "_" => Kind::Wildcard,
            word if is_keyword(word) => Kind::Keyword,
            _ => Kind::Identifier,
        }
    }

    fn dollar(&mut self) -> Kind {
        let start = self.at + 1;
        self.at = operator::identifier_end(self.source, start);
        let name = &self.bytes[start..self.at];
        if name.iter().all(u8::is_ascii_digit) {
            Kind::Dollar
        } else {
            Kind::Identifier
        }
    }

    fn escaped_identifier(&mut self) -> Result<Kind, Unformattable> {
        let start = self.at;
        let rest = &self.bytes[start + 1..];
        match memchr::memchr2(b'`', b'\n', rest) {
            Some(end) if rest[end] == b'`' && end > 0 => {
                self.at = start + end + 2;
                Ok(Kind::Identifier)
            }
            _ => refuse(start, "a backtick is never closed"),
        }
    }

    fn symbol(&mut self) -> Result<Kind, Unformattable> {
        let start = self.at;
        if self.bytes[start..].starts_with(b"<#") {
            let line = &self.source[start..trivia::line_end(self.bytes, start)];
            if let Some(end) = line.find("#>") {
                self.at = start + end + 2;
                return Ok(Kind::Identifier);
            }
        }
        let mut end = operator::operator_end(self.source, start);
        if end == start {
            if operator::starts_identifier(self.source, start) {
                return Ok(self.word());
            }
            return refuse(start, "this character has no meaning in Swift");
        }
        for slash in memchr::memchr_iter(b'/', &self.bytes[start..end]) {
            let Some(regex_end) = regex::operator_as_regex(
                self.bytes,
                start,
                start + slash,
                self.previous,
                self.source,
            ) else {
                continue;
            };
            if slash > 0 {
                end = start + slash;
                break;
            }
            self.at = regex_end;
            return Ok(Kind::Regex);
        }
        self.at = end;
        operator::classify(self.bytes, start, end).map_or_else(
            || refuse(start, "the end of a comment that never started"),
            Ok,
        )
    }

    fn pound(&mut self) -> Result<Kind, Unformattable> {
        let start = self.at;
        let pounds = self.bytes[start..]
            .iter()
            .take_while(|byte| **byte == b'#')
            .count();
        match self.bytes.get(start + pounds) {
            Some(b'"') => return self.string(pounds),
            Some(b'/') => {
                if let Some(end) = regex::extended(self.bytes, start, pounds) {
                    self.at = end;
                    return Ok(Kind::Regex);
                }
            }
            _ => {}
        }
        self.at += 1;
        let end = operator::identifier_end(self.source, self.at);
        let kind = match &self.source[self.at..end] {
            "if" => Kind::PoundIf,
            "else" => Kind::PoundElse,
            "elseif" => Kind::PoundElseif,
            "endif" => Kind::PoundEndif,
            "available" => Kind::PoundAvailable,
            "unavailable" => Kind::PoundUnavailable,
            "sourceLocation" => Kind::PoundSourceLocation,
            _ => return Ok(Kind::Pound),
        };
        self.at = end;
        Ok(kind)
    }

    fn number(&mut self) -> Kind {
        let start = self.at;
        let after_period = self.previous.is_some_and(|previous| {
            previous.kind == Kind::Period && previous.end as usize == start
        });
        let digits = |lexer: &mut Self, is_digit: fn(u8) -> bool| {
            while is_digit(lexer.byte(0)) || lexer.byte(0) == b'_' {
                lexer.at += 1;
            }
        };
        let is_hex = self.byte(0) == b'0' && self.byte(1) == b'x';
        let is_digit: fn(u8) -> bool = if is_hex {
            self.at += 2;
            |byte| byte.is_ascii_hexdigit()
        } else {
            |byte| byte.is_ascii_digit()
        };
        digits(self, is_digit);
        let mut kind = Kind::Integer;
        let fraction_start = self.byte(1);
        let has_fraction = if is_hex {
            is_digit(fraction_start) && self.has_hex_exponent()
        } else {
            is_digit(fraction_start)
        };
        if self.byte(0) == b'.' && !after_period && has_fraction {
            self.at += 1;
            digits(self, is_digit);
            kind = Kind::Float;
        }
        let exponent = if is_hex { *b"pP" } else { *b"eE" };
        if exponent.contains(&self.byte(0)) {
            let sign = usize::from(matches!(self.byte(1), b'+' | b'-'));
            if self.byte(1 + sign).is_ascii_digit() {
                self.at += 1 + sign;
                digits(self, |byte| byte.is_ascii_digit());
                kind = Kind::Float;
            }
        }
        self.at = operator::identifier_end(self.source, self.at);
        kind
    }

    fn has_hex_exponent(&self) -> bool {
        self.bytes[self.at + 1..]
            .iter()
            .find(|byte| !byte.is_ascii_hexdigit() && **byte != b'_')
            .is_some_and(|byte| matches!(byte, b'p' | b'P'))
    }

    fn string(&mut self, pounds: usize) -> Result<Kind, Unformattable> {
        const UNCLOSED: &str = "a string is never closed";
        let start = self.at;
        let quotes = start + pounds;
        let is_multiline =
            self.bytes[quotes..].starts_with(b"\"\"\"") && self.opens_multiline(quotes, pounds);
        let width = if is_multiline { 3 } else { 1 };
        let mut at = quotes + width;
        loop {
            match self.bytes.get(at) {
                None => return refuse(start, UNCLOSED),
                Some(b'\n') if !is_multiline => return refuse(start, UNCLOSED),
                Some(b'"') if self.closes(at, width, pounds) => {
                    self.at = at + width + pounds;
                    return Ok(if is_multiline {
                        Kind::MultilineString
                    } else {
                        Kind::String
                    });
                }
                Some(b'\\') if self.has_pounds(at + 1, pounds) => {
                    at += 1 + pounds;
                    if self.bytes.get(at) == Some(&b'(') {
                        at = self.interpolation(at)?;
                    } else if self.bytes.get(at).is_some_and(|byte| *byte != b'\n') {
                        at += 1;
                    }
                }
                Some(_) => at += 1,
            }
        }
    }

    fn opens_multiline(&self, quotes: usize, pounds: usize) -> bool {
        if pounds == 0 {
            return true;
        }
        let end = trivia::line_end(self.bytes, quotes);
        !(quotes + 1..end).any(|at| self.closes(at, 1, pounds))
    }

    fn has_pounds(&self, at: usize, pounds: usize) -> bool {
        self.bytes
            .get(at..at + pounds)
            .is_some_and(|run| run.iter().all(|byte| *byte == b'#'))
    }

    fn closes(&self, at: usize, width: usize, pounds: usize) -> bool {
        self.bytes
            .get(at..at + width)
            .is_some_and(|run| run.iter().all(|byte| *byte == b'"'))
            && self.has_pounds(at + width, pounds)
    }

    fn interpolation(&mut self, open: usize) -> Result<usize, Unformattable> {
        if self.depth == MAX_INTERPOLATIONS {
            return refuse(open, "strings are nested too deeply");
        }
        self.depth += 1;
        let (at, previous) = (self.at, self.previous);
        self.at = open;
        self.previous = None;
        let mut brackets = 0_usize;
        loop {
            let token = self.next()?;
            match token.kind {
                Kind::Eof => return refuse(open, "an interpolation is never closed"),
                Kind::LeftParen => brackets += 1,
                Kind::RightParen => {
                    brackets -= 1;
                    if brackets == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
        let end = self.at;
        self.at = at;
        self.previous = previous;
        self.depth -= 1;
        Ok(end)
    }
}
