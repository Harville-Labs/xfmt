use memchr::{memchr, memmem};

use super::{
    Dialect,
    token::{Comment, Kind, Token, keyword},
};
use crate::Unformattable;

const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";

struct Lexer<'a> {
    source: &'a [u8],
    dialect: Dialect,
    tokens: &'a mut Vec<Token>,
    comments: &'a mut Vec<Comment>,
    at: usize,
    /// How many `{` are open in each value of a backtick string.
    values: Vec<u32>,
}

/// Splits a file into tokens and comments. The last token is always `Eof`.
pub(super) fn lex(
    source: &[u8],
    dialect: Dialect,
    tokens: &mut Vec<Token>,
    comments: &mut Vec<Comment>,
) -> Result<(), Unformattable> {
    tokens.clear();
    comments.clear();
    let mut lexer = Lexer {
        source,
        dialect,
        tokens,
        comments,
        at: start_of_code(source),
        values: Vec::new(),
    };
    if lexer.byte(0) == b'#' {
        let end = lexer.line_end(lexer.at);
        lexer.comment(end, false);
    }
    while let Some(&byte) = source.get(lexer.at) {
        lexer.token(byte)?;
    }
    lexer.push(Kind::Eof, source.len());
    Ok(())
}

pub(super) fn start_of_code(source: &[u8]) -> usize {
    if source.starts_with(BYTE_ORDER_MARK) {
        BYTE_ORDER_MARK.len()
    } else {
        0
    }
}

fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

impl Lexer<'_> {
    fn byte(&self, distance: usize) -> u8 {
        self.source.get(self.at + distance).copied().unwrap_or(0)
    }

    fn push(&mut self, kind: Kind, end: usize) {
        self.tokens.push(Token {
            start: self.at as u32,
            end: end as u32,
            kind,
        });
        self.at = end;
    }

    fn comment(&mut self, end: usize, is_block: bool) {
        self.comments.push(Comment {
            start: self.at as u32,
            end: end as u32,
            is_block,
        });
        self.at = end;
    }

    fn error<T>(&self, reason: &'static str) -> Result<T, Unformattable> {
        Err(Unformattable {
            offset: self.at,
            reason,
        })
    }

    fn line_end(&self, from: usize) -> usize {
        memchr(b'\n', &self.source[from..]).map_or(self.source.len(), |length| from + length)
    }

    fn token(&mut self, byte: u8) -> Result<(), Unformattable> {
        match byte {
            b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c' => self.at += 1,
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => self.word(),
            0x80.. if self.dialect == Dialect::Lua => self.word(),
            b'0'..=b'9' => self.number(),
            b'.' if self.byte(1).is_ascii_digit() => self.number(),
            b'-' if self.byte(1) == b'-' => return self.dashes(),
            b'"' | b'\'' => return self.string(byte),
            b'`' => return self.template(1, Kind::TemplateStart, Kind::PlainTemplate),
            b'}' if self.values.last() == Some(&0) => {
                self.values.pop();
                return self.template(1, Kind::TemplateMiddle, Kind::TemplateEnd);
            }
            b'[' if matches!(self.byte(1), b'[' | b'=') => match self.long_end(self.at) {
                Some(Some(end)) => self.push(Kind::LongString, end),
                Some(None) => return self.error("this text never ends"),
                None => self.push(Kind::LeftSquare, self.at + 1),
            },
            _ => return self.symbol(byte),
        }
        Ok(())
    }

    fn word(&mut self) {
        let is_part = |byte: &u8| is_name(*byte) || *byte >= 0x80 && self.dialect == Dialect::Lua;
        let rest = &self.source[self.at..];
        let length = rest.iter().take_while(|byte| is_part(byte)).count();
        let kind = keyword(&rest[..length]).unwrap_or(Kind::Name);
        self.push(kind, self.at + length);
    }

    fn number(&mut self) {
        let start = self.at;
        let mut end = start;
        let byte = |at: usize| self.source.get(at).copied().unwrap_or(0);
        while matches!(byte(end), b'0'..=b'9' | b'.' | b'_') {
            end += 1;
        }
        if matches!(byte(end), b'e' | b'E') && matches!(byte(end + 1), b'+' | b'-') {
            end += 2;
        }
        while is_name(byte(end)) {
            end += 1;
        }
        let is_hexadecimal = matches!(byte(start + 1), b'x' | b'X');
        if self.dialect == Dialect::Lua && is_hexadecimal {
            if byte(end) == b'.' && byte(end + 1) != b'.' {
                end += 1;
                while is_name(byte(end)) {
                    end += 1;
                }
            }
            if matches!(byte(end - 1), b'p' | b'P') && matches!(byte(end), b'+' | b'-') {
                end += 1;
                while is_name(byte(end)) {
                    end += 1;
                }
            }
        }
        self.push(Kind::Number, end);
    }

    /// The end of the text that `[[` or `[=[` opens at `from`. The outer level is `None` if
    /// nothing opens there, and the inner one if it never ends.
    fn long_end(&self, from: usize) -> Option<Option<usize>> {
        let rest = self.source.get(from + 1..)?;
        let level = rest.iter().take_while(|&&byte| byte == b'=').count();
        if rest.get(level) != Some(&b'[') {
            return None;
        }
        let body = from + level + 2;
        let mut at = body;
        loop {
            let Some(found) = memmem::find(&self.source[at..], b"]") else {
                return Some(None);
            };
            let close = at + found + 1;
            let equals = &self.source[close..self.source.len().min(close + level)];
            let is_end = equals.len() == level && equals.iter().all(|&byte| byte == b'=');
            if is_end && self.source.get(close + level) == Some(&b']') {
                return Some(Some(close + level + 1));
            }
            at = close;
        }
    }

    fn dashes(&mut self) -> Result<(), Unformattable> {
        if self.byte(2) == b'['
            && let Some(end) = self.long_end(self.at + 2)
        {
            let Some(end) = end else {
                return self.error("this comment never ends");
            };
            self.comment(end, true);
            return Ok(());
        }
        self.comment(self.line_end(self.at), false);
        Ok(())
    }

    fn string(&mut self, quote: u8) -> Result<(), Unformattable> {
        let mut at = self.at + 1;
        while let Some(&byte) = self.source.get(at) {
            match byte {
                b'\\' => at = self.after_escape(at),
                b'\n' => break,
                _ if byte == quote => {
                    self.push(Kind::String, at + 1);
                    return Ok(());
                }
                _ => at += 1,
            }
        }
        self.error("this text never ends")
    }

    fn after_escape(&self, at: usize) -> usize {
        if self.source.get(at + 1) != Some(&b'z') {
            return at + 2;
        }
        let rest = &self.source[at + 2..];
        let blank = rest.iter().take_while(|byte| byte.is_ascii_whitespace());
        at + 2 + blank.count()
    }

    /// Reads the text of a backtick string up to a value or its end.
    fn template(&mut self, skip: usize, opens: Kind, closes: Kind) -> Result<(), Unformattable> {
        let mut at = self.at + skip;
        while let Some(&byte) = self.source.get(at) {
            match byte {
                b'\\' => at = self.after_escape(at),
                b'`' => {
                    self.push(closes, at + 1);
                    return Ok(());
                }
                b'{' if self.source.get(at + 1) == Some(&b'{') => {
                    self.at = at;
                    return self.error("a space should stand between these two braces");
                }
                b'{' => {
                    self.push(opens, at + 1);
                    self.values.push(0);
                    return Ok(());
                }
                b'\n' => break,
                _ => at += 1,
            }
        }
        self.error("this text never ends")
    }

    fn symbol(&mut self, byte: u8) -> Result<(), Unformattable> {
        let (second, third) = (self.byte(1), self.byte(2));
        let (kind, length) = match (byte, second) {
            (b'.', b'.') if third == b'.' => (Kind::Dots, 3),
            (b'.', b'.') if third == b'=' => (Kind::Update, 3),
            (b'.', b'.') => (Kind::Concat, 2),
            (b'/', b'/') if third == b'=' => (Kind::Update, 3),
            (b'/', b'/') => (Kind::DoubleSlash, 2),
            (b'+' | b'-' | b'*' | b'/' | b'%' | b'^', b'=') => (Kind::Update, 2),
            (b'-', b'>') => (Kind::Arrow, 2),
            (b':', b':') => (Kind::DoubleColon, 2),
            (b'=', b'=') => (Kind::Equal, 2),
            (b'~', b'=') => (Kind::NotEqual, 2),
            (b'<', b'=') => (Kind::LessEqual, 2),
            (b'>', b'=') => (Kind::GreaterEqual, 2),
            _ => match single(byte) {
                Some(kind) => (kind, 1),
                None => return self.error("this character can't stand here"),
            },
        };
        if let Some(open) = self.values.last_mut() {
            match kind {
                Kind::LeftBrace => *open += 1,
                Kind::RightBrace => *open -= 1,
                _ => {}
            }
        }
        self.push(kind, self.at + length);
        Ok(())
    }
}

fn single(byte: u8) -> Option<Kind> {
    Some(match byte {
        b'(' => Kind::LeftParen,
        b')' => Kind::RightParen,
        b'{' => Kind::LeftBrace,
        b'}' => Kind::RightBrace,
        b'[' => Kind::LeftSquare,
        b']' => Kind::RightSquare,
        b',' => Kind::Comma,
        b';' => Kind::Semicolon,
        b':' => Kind::Colon,
        b'.' => Kind::Period,
        b'?' => Kind::Question,
        b'@' => Kind::At,
        b'|' => Kind::Pipe,
        b'&' => Kind::Ampersand,
        b'~' => Kind::Tilde,
        b'#' => Kind::Hash,
        b'+' => Kind::Plus,
        b'-' => Kind::Minus,
        b'*' => Kind::Star,
        b'/' => Kind::Slash,
        b'%' => Kind::Percent,
        b'^' => Kind::Caret,
        b'<' => Kind::Less,
        b'>' => Kind::Greater,
        b'=' => Kind::Assign,
        _ => return None,
    })
}
