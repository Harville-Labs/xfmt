use memchr::{memchr, memchr3, memmem};

use super::token::{Kind, Token};
use crate::Unformattable;

const UNCLOSED: &str = "a string is not closed on its line";
const UNCLOSED_HEREDOC: &str =
    "nothing ends this `<<` text. Its last line has to be the marker alone";
const UNCLOSED_COMMENT: &str = "a `/*` comment is not closed";
const UNCLOSED_TEMPLATE: &str = "a `${` or `%{` is not closed";
const UNMARKED: &str = "a `<<` has to be followed by a marker, such as `EOF`, and a new line";
const UNKNOWN: &str = "HCL has no such character here";
const DEEP: &str = "it is nested too deeply";
const MAX_MODES: usize = 128;

/// What the text at some place is part of.
#[derive(Debug, Clone, Copy)]
enum Mode {
    /// Code, with the number of open braces in it.
    Code(u32),
    Quoted,
    /// A heredoc, and where its marker is.
    Heredoc(usize, usize),
}

struct Lexer<'a> {
    source: &'a [u8],
    at: usize,
    tokens: &'a mut Vec<Token>,
    modes: Vec<Mode>,
}

pub(super) fn read(source: &[u8], tokens: &mut Vec<Token>) -> Result<(), Unformattable> {
    tokens.clear();
    let mut lexer = Lexer {
        source,
        at: 0,
        tokens,
        modes: vec![Mode::Code(0)],
    };
    while lexer.at < source.len() {
        match lexer.modes.last() {
            Some(&Mode::Quoted) => lexer.quoted()?,
            Some(&Mode::Heredoc(start, end)) => lexer.heredoc(&source[start..end])?,
            _ => lexer.code()?,
        }
    }
    match lexer.modes.last() {
        Some(Mode::Quoted) => lexer.fail(UNCLOSED),
        Some(Mode::Heredoc(..)) => lexer.fail(UNCLOSED_HEREDOC),
        _ if lexer.modes.len() > 1 => lexer.fail(UNCLOSED_TEMPLATE),
        _ => Ok(()),
    }
}

impl Lexer<'_> {
    fn fail<T>(&self, reason: &'static str) -> Result<T, Unformattable> {
        Err(Unformattable {
            offset: self.at,
            reason,
        })
    }

    fn push(&mut self, kind: Kind, length: usize) {
        let narrow = |offset: usize| u32::try_from(offset).unwrap_or(u32::MAX);
        let end = (self.at + length).min(self.source.len());
        self.tokens.push(Token {
            kind,
            start: narrow(self.at),
            end: narrow(end),
        });
        self.at = end;
    }

    fn enter(&mut self, mode: Mode) -> Result<(), Unformattable> {
        if self.modes.len() >= MAX_MODES {
            return self.fail(DEEP);
        }
        self.modes.push(mode);
        Ok(())
    }

    fn code(&mut self) -> Result<(), Unformattable> {
        let rest = &self.source[self.at..];
        let (kind, length) = match *rest {
            [b' ' | b'\t', ..] => {
                self.at += 1;
                return Ok(());
            }
            [b'\n', ..] => (Kind::Newline, 1),
            [b'#', ..] | [b'/', b'/', ..] => (
                Kind::Comment,
                memchr(b'\n', rest).map_or(rest.len(), |end| end + 1),
            ),
            [b'/', b'*', ..] => match memmem::find(&rest[2..], b"*/") {
                Some(end) => (Kind::Comment, end + 4),
                None => return self.fail(UNCLOSED_COMMENT),
            },
            [b'"', ..] => {
                self.enter(Mode::Quoted)?;
                (Kind::OpenQuote, 1)
            }
            [b'<', b'<', ..] => return self.open_heredoc(rest),
            [b'0'..=b'9', ..] => (Kind::Number, number_length(rest)),
            [b'~', b'}', ..] if self.closes_template() => (Kind::CloseTemplate, 2),
            [b'}', ..] if self.closes_template() => (Kind::CloseTemplate, 1),
            [b'.', b'.', b'.', ..] => (Kind::Ellipsis, 3),
            [b':', b':', ..] => (Kind::Namespace, 2),
            [b'=', b'>', ..] => (Kind::Arrow, 2),
            [b'=' | b'!' | b'<' | b'>', b'=', ..] | [b'&', b'&', ..] | [b'|', b'|', ..] => {
                (Kind::Comparison, 2)
            }
            [first, ..] => match symbol(first) {
                Some(kind) => (kind, 1),
                None => (Kind::Name, name_length(rest)),
            },
            [] => return Ok(()),
        };
        if length == 0 {
            return self.fail(UNKNOWN);
        }
        match (kind, self.modes.last_mut()) {
            (Kind::OpenBrace, Some(Mode::Code(braces))) => *braces += 1,
            (Kind::CloseBrace, Some(Mode::Code(braces))) => *braces = braces.saturating_sub(1),
            (Kind::CloseTemplate, _) => {
                self.modes.pop();
            }
            _ => {}
        }
        self.push(kind, length);
        Ok(())
    }

    /// Whether a `}` here ends a `${`, and not an object.
    fn closes_template(&self) -> bool {
        self.modes.len() > 1 && matches!(self.modes.last(), Some(Mode::Code(0)))
    }

    fn open_heredoc(&mut self, rest: &[u8]) -> Result<(), Unformattable> {
        let marker = if rest.get(2) == Some(&b'-') { 3 } else { 2 };
        let length = name_length(&rest[marker..]);
        if length == 0 || rest.get(marker + length) != Some(&b'\n') {
            return self.fail(UNMARKED);
        }
        let start = self.at + marker;
        self.enter(Mode::Heredoc(start, start + length))?;
        self.push(Kind::OpenHeredoc, marker + length + 1);
        Ok(())
    }

    /// Reads a piece of a string: its end, the start of a `${`, or the text up to either.
    fn quoted(&mut self) -> Result<(), Unformattable> {
        let rest = &self.source[self.at..];
        let mut length = 0;
        while let Some(&byte) = rest.get(length) {
            length += match byte {
                b'"' => break,
                b'\n' => return self.fail(UNCLOSED),
                b'\\' if rest.get(length + 1) != Some(&b'\n') => 2,
                b'$' | b'%' => match text_at_sign(&rest[length..]) {
                    Some(text) => text,
                    None => break,
                },
                _ => 1,
            };
        }
        if length > 0 {
            self.push(Kind::Text, length);
        } else if rest[0] == b'"' {
            self.modes.pop();
            self.push(Kind::CloseQuote, 1);
        } else {
            self.open_template()?;
        }
        Ok(())
    }

    fn open_template(&mut self) -> Result<(), Unformattable> {
        let has_tilde = self.source.get(self.at + 2) == Some(&b'~');
        let kind = if self.source[self.at] == b'$' {
            Kind::OpenTemplate
        } else {
            Kind::OpenDirective
        };
        self.enter(Mode::Code(0))?;
        self.push(kind, 2 + usize::from(has_tilde));
        Ok(())
    }

    /// Reads a line of a heredoc, or the part of it up to a `${`.
    fn heredoc(&mut self, marker: &[u8]) -> Result<(), Unformattable> {
        let rest = &self.source[self.at..];
        let starts_line = self.source[self.at - 1] == b'\n';
        if starts_line {
            let line = &rest[..memchr(b'\n', rest).unwrap_or(rest.len())];
            if line.trim_ascii() == marker {
                self.modes.pop();
                self.push(Kind::CloseHeredoc, line.trim_ascii_end().len());
                return Ok(());
            }
        }
        let mut length = 0;
        while let Some(offset) = memchr3(b'$', b'%', b'\n', &rest[length..]) {
            length += offset;
            if rest[length] == b'\n' {
                self.push(Kind::Text, length + 1);
                return Ok(());
            }
            match text_at_sign(&rest[length..]) {
                Some(text) => length += text,
                None if length == 0 => return self.open_template(),
                None => {
                    self.push(Kind::Text, length);
                    return Ok(());
                }
            }
        }
        self.push(Kind::Text, rest.len());
        Ok(())
    }
}

/// How much of the text at a `$` or `%` is only text, or `None` if a template starts there.
fn text_at_sign(rest: &[u8]) -> Option<usize> {
    match *rest {
        [_, b'{', ..] => None,
        [sign, next, b'{', ..] if next == sign => Some(3),
        _ => Some(1),
    }
}

fn symbol(byte: u8) -> Option<Kind> {
    Some(match byte {
        b'{' => Kind::OpenBrace,
        b'}' => Kind::CloseBrace,
        b'[' => Kind::OpenBracket,
        b']' => Kind::CloseBracket,
        b'(' => Kind::OpenParen,
        b')' => Kind::CloseParen,
        b'.' => Kind::Dot,
        b',' => Kind::Comma,
        b':' => Kind::Colon,
        b'?' => Kind::Question,
        b'=' => Kind::Equal,
        b'!' => Kind::Bang,
        b'-' => Kind::Minus,
        b'*' => Kind::Star,
        b'+' | b'/' | b'%' => Kind::Arithmetic,
        b'<' | b'>' => Kind::Comparison,
        _ => return None,
    })
}

fn number_length(text: &[u8]) -> usize {
    let digits = |from: usize| {
        let rest = text.get(from..).unwrap_or_default();
        rest.iter().take_while(|byte| byte.is_ascii_digit()).count()
    };
    let mut length = digits(0);
    if text.get(length) == Some(&b'.') && digits(length + 1) > 0 {
        length += 1 + digits(length + 1);
    }
    if matches!(text.get(length), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(text.get(length + 1), Some(b'+' | b'-')));
        if digits(length + 1 + sign) > 0 {
            length += 1 + sign + digits(length + 1 + sign);
        }
    }
    length
}

/// The length of the name at the start of a text. A `-` can be part of it.
fn name_length(text: &[u8]) -> usize {
    let is_first = |byte: u8| byte.is_ascii_alphabetic() || byte == b'_' || byte >= 0x80;
    if !text.first().copied().is_some_and(is_first) {
        return 0;
    }
    text.iter()
        .take_while(|&&byte| is_first(byte) || byte.is_ascii_digit() || byte == b'-')
        .count()
}
