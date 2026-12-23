use memchr::{memchr, memchr_iter, memmem};

use super::{
    number,
    token::{Comment, Group, Kind, Token},
};
use crate::Unformattable;

/// The tokens and comments of a file.
#[derive(Default)]
pub struct Lexed {
    /// The first token is a placeholder, so that no real one has the index 0.
    pub tokens: Vec<Token>,
    pub comments: Vec<Comment>,
    pub(super) groups: Vec<Group>,
    /// Where each line starts.
    pub(super) lines: Vec<u32>,
}

impl Lexed {
    /// Returns the line, counted from 1, that `offset` is on.
    pub(super) fn line_of(&self, offset: u32) -> u32 {
        self.lines.partition_point(|&start| start <= offset) as u32
    }

    /// Works out the line of each token and comment again, after some lines became one.
    pub(super) fn update_lines(&mut self) {
        let mut line = 1;
        for token in &mut self.tokens[1..] {
            while self
                .lines
                .get(line)
                .is_some_and(|start| *start <= token.start)
            {
                line += 1;
            }
            token.line = line as u32;
        }
        for index in 0..self.comments.len() {
            self.comments[index].line = self.line_of(self.comments[index].offset);
        }
    }

    pub(super) fn read(&mut self, source: &str) -> Result<(), Unformattable> {
        self.tokens.clear();
        self.comments.clear();
        self.groups.clear();
        self.lines.clear();
        self.lines.push(0);
        let breaks = memchr_iter(b'\n', source.as_bytes());
        self.lines.extend(breaks.map(|at| at as u32 + 1));
        self.tokens.push(Token {
            start: 0,
            end: 0,
            line: 0,
            kind: Kind::None,
            is_documented: false,
            is_remarked: false,
        });
        let mut lexer = Lexer {
            text: source,
            source: source.as_bytes(),
            at: 0,
            line: 1,
            ends_statement: false,
            waiting: 0,
            lexed: self,
        };
        lexer.run()
    }
}

struct Lexer<'a> {
    text: &'a str,
    source: &'a [u8],
    at: usize,
    line: u32,
    /// Whether a line break here ends the statement.
    ends_statement: bool,
    /// The first comment that belongs to no group yet.
    waiting: usize,
    lexed: &'a mut Lexed,
}

impl Lexer<'_> {
    fn byte(&self, at: usize) -> u8 {
        self.source.get(at).copied().unwrap_or(0)
    }

    fn fail(&self, offset: usize, reason: &'static str) -> Unformattable {
        Unformattable { offset, reason }
    }

    fn run(&mut self) -> Result<(), Unformattable> {
        if self.source.starts_with("\u{feff}".as_bytes()) {
            self.at = "\u{feff}".len();
        }
        while let Some(&byte) = self.source.get(self.at) {
            match byte {
                b' ' | b'\t' => self.at += 1,
                b'\n' => {
                    let next = self.at + 1;
                    if self.ends_statement {
                        self.push(Kind::Newline, self.at, next);
                    }
                    self.at = next;
                    self.line += 1;
                }
                b'a'..=b'z' | b'A'..=b'Z' | b'_' => self.word(),
                b'0'..=b'9' => self.number()?,
                b'.' if self.byte(self.at + 1).is_ascii_digit() => self.number()?,
                b'"' | b'\'' => self.quoted(byte)?,
                b'`' => self.raw()?,
                b'/' if matches!(self.byte(self.at + 1), b'/' | b'*') => self.comment()?,
                0x80.. => {
                    if !self.text[self.at..].starts_with(char::is_alphabetic) {
                        return Err(self.fail(self.at, "Go has no such character"));
                    }
                    self.word();
                }
                _ => self.operator(byte)?,
            }
        }
        if self.ends_statement {
            self.push(Kind::Newline, self.at, self.at);
        }
        self.push(Kind::End, self.at, self.at);
        Ok(())
    }

    /// Adds a token on the current line and goes on behind it.
    fn push(&mut self, kind: Kind, start: usize, end: usize) {
        let mut token = Token {
            start: start as u32,
            end: end as u32,
            line: self.line,
            kind,
            is_documented: false,
            is_remarked: false,
        };
        if self.waiting < self.lexed.comments.len() {
            self.attach(&mut token);
        }
        self.lexed.tokens.push(token);
        self.ends_statement = kind.ends_statement();
        self.at = end;
    }

    /// Groups the comments before `token`, and notes which stand next to what.
    fn attach(&mut self, token: &mut Token) {
        let count = self.lexed.comments.len();
        let previous = self.lexed.tokens.last().map_or(0, |token| token.line);
        if self.lexed.comments[self.waiting].line == previous {
            let end = self.group(0);
            let next = self.lexed.comments.get(self.waiting);
            let next = next.map_or(token.line, |comment| comment.line);
            let is_last = self.waiting == count;
            token.is_remarked = next != end
                || is_last && matches!(token.kind, Kind::Semicolon | Kind::Newline | Kind::End);
        }
        while self.waiting < count {
            token.is_documented = self.group(1) + 1 == token.line;
        }
    }

    /// Takes the comments that are at most `gap` lines apart, and returns the line they end on.
    fn group(&mut self, gap: u32) -> u32 {
        let first = self.waiting;
        let mut end = self.lexed.comments[first].line;
        while let Some(&comment) = self.lexed.comments.get(self.waiting)
            && comment.line <= end + gap
        {
            let text = &self.source[comment.start as usize..comment.end as usize];
            end = comment.line + memchr_iter(b'\n', text).count() as u32;
            self.waiting += 1;
        }
        self.lexed.groups.push(Group {
            first: first as u32,
            end: self.waiting as u32,
        });
        end
    }

    fn word(&mut self) {
        let start = self.at;
        let mut end = start;
        while let Some(&byte) = self.source.get(end) {
            if byte.is_ascii_alphanumeric() || byte == b'_' {
                end += 1;
            } else if byte < 0x80 {
                break;
            } else {
                match self.text[end..].chars().next() {
                    Some(letter) if letter.is_alphanumeric() => end += letter.len_utf8(),
                    _ => break,
                }
            }
        }
        self.push(Kind::keyword(&self.source[start..end]), start, end);
    }

    fn number(&mut self) -> Result<(), Unformattable> {
        let (kind, length) = number::read(&self.source[self.at..])
            .ok_or_else(|| self.fail(self.at, "this number is not valid Go"))?;
        self.push(kind, self.at, self.at + length);
        Ok(())
    }

    fn quoted(&mut self, quote: u8) -> Result<(), Unformattable> {
        let start = self.at;
        let mut at = start + 1;
        loop {
            match self.byte(at) {
                b'\\' => at += 2,
                b'\n' => break,
                0 if at >= self.source.len() => break,
                byte if byte == quote => {
                    let kind = if quote == b'"' {
                        Kind::Text
                    } else {
                        Kind::Character
                    };
                    self.push(kind, start, at + 1);
                    return Ok(());
                }
                _ => at += 1,
            }
        }
        Err(self.fail(start, "this quote is never closed"))
    }

    fn raw(&mut self) -> Result<(), Unformattable> {
        let start = self.at;
        let length = memchr(b'`', &self.source[start + 1..])
            .ok_or_else(|| self.fail(start, "this quote is never closed"))?;
        let end = start + length + 2;
        self.push(Kind::Text, start, end);
        self.line += memchr_iter(b'\n', &self.source[start..end]).count() as u32;
        Ok(())
    }

    fn comment(&mut self) -> Result<(), Unformattable> {
        let start = self.at;
        let rest = &self.source[start..];
        let is_line = rest[1] == b'/';
        let length = if is_line {
            memchr(b'\n', rest).unwrap_or(rest.len())
        } else {
            let close = memmem::find(&rest[2..], b"*/");
            close.ok_or_else(|| self.fail(start, "this comment is never closed"))? + 4
        };
        self.lexed.comments.push(Comment {
            start: start as u32,
            end: (start + length) as u32,
            offset: start as u32,
            line: self.line,
        });
        if !is_line && let Some(offset) = memchr(b'\n', &rest[..length]) {
            if self.ends_statement {
                self.push(Kind::Newline, start + offset, start + offset + 1);
            }
            self.line += memchr_iter(b'\n', &rest[..length]).count() as u32;
        }
        self.at = start + length;
        Ok(())
    }

    fn operator(&mut self, byte: u8) -> Result<(), Unformattable> {
        let (next, third) = (self.byte(self.at + 1), self.byte(self.at + 2));
        let (kind, length) = match (byte, next) {
            (b'(', _) => (Kind::OpenParenthesis, 1),
            (b')', _) => (Kind::CloseParenthesis, 1),
            (b'[', _) => (Kind::OpenBracket, 1),
            (b']', _) => (Kind::CloseBracket, 1),
            (b'{', _) => (Kind::OpenBrace, 1),
            (b'}', _) => (Kind::CloseBrace, 1),
            (b',', _) => (Kind::Comma, 1),
            (b';', _) => (Kind::Semicolon, 1),
            (b'.', b'.') if third == b'.' => (Kind::Ellipsis, 3),
            (b'.', _) => (Kind::Dot, 1),
            (b':', b'=') => (Kind::Define, 2),
            (b':', _) => (Kind::Colon, 1),
            (b'=', b'=') => (Kind::Equal, 2),
            (b'=', _) => (Kind::Assign, 1),
            (b'!', b'=') => (Kind::NotEqual, 2),
            (b'!', _) => (Kind::Not, 1),
            (b'~', _) => (Kind::Tilde, 1),
            (b'+', b'+') => (Kind::Increment, 2),
            (b'-', b'-') => (Kind::Decrement, 2),
            (b'<', b'-') => (Kind::Arrow, 2),
            (b'<', b'=') => (Kind::LessEqual, 2),
            (b'>', b'=') => (Kind::GreaterEqual, 2),
            (b'&', b'&') => (Kind::LogicalAnd, 2),
            (b'|', b'|') => (Kind::LogicalOr, 2),
            (b'<', b'<') => (Kind::ShiftLeft, 2),
            (b'>', b'>') => (Kind::ShiftRight, 2),
            (b'&', b'^') => (Kind::AndNot, 2),
            (b'<', _) => (Kind::Less, 1),
            (b'>', _) => (Kind::Greater, 1),
            (b'&', _) => (Kind::And, 1),
            (b'|', _) => (Kind::Or, 1),
            (b'+', _) => (Kind::Plus, 1),
            (b'-', _) => (Kind::Minus, 1),
            (b'*', _) => (Kind::Star, 1),
            (b'/', _) => (Kind::Slash, 1),
            (b'%', _) => (Kind::Percent, 1),
            (b'^', _) => (Kind::Caret, 1),
            _ => return Err(self.fail(self.at, "Go has no such character")),
        };
        let is_compound = kind.precedence() >= 4 && self.byte(self.at + length) == b'=';
        if is_compound {
            self.push(Kind::AssignWith, self.at, self.at + length + 1);
        } else {
            self.push(kind, self.at, self.at + length);
        }
        Ok(())
    }
}
