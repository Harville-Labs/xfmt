use memchr::memrchr;
use xfmt_syntax::{Grammar, Kind, Span, Syntax};

use crate::{code::Code, fstring, interner::Interner};

const STARTS_LINE: u32 = 1 << 31;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Token {
    start: u32,
    end: u32,
    code: u32,
}

impl Token {
    pub(crate) fn start(&self) -> usize {
        self.start as usize
    }

    pub(crate) fn end(&self) -> usize {
        self.end as usize
    }

    pub(crate) fn code(&self) -> Code {
        Code(self.code & !STARTS_LINE)
    }

    pub(crate) fn starts_line(&self) -> bool {
        self.code & STARTS_LINE != 0
    }

    pub(crate) fn text<'a>(&self, source: &'a [u8]) -> &'a [u8] {
        &source[self.start()..self.end()]
    }

    pub(crate) fn indent(&self, source: &[u8]) -> usize {
        let before = &source[..self.start()];
        let spaces = before.iter().rev().take_while(|&&byte| byte == b' ');
        let spaces = spaces.count();
        if matches!(before.iter().rev().nth(spaces), None | Some(b'\n')) {
            return spaces;
        }
        let line = memrchr(b'\n', before).map_or(0, |newline| newline + 1);
        before[line..].iter().fold(0, |column, byte| match byte {
            b'\t' => (column / 8 + 1) * 8,
            b'\x0c' => 0,
            _ => column + 1,
        })
    }
}

/// The bracket that ends the one at `open`, if it is one of the next `most` tokens.
pub(crate) fn close_within(tokens: &[Token], open: usize, most: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open).take(most) {
        let code = token.code();
        if code.opens() {
            depth += 1;
        } else if code.closes() {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Newline,
    Word,
    Digit,
    Symbol,
}

static CLASSES: [Class; 256] = classes();

const fn classes() -> [Class; 256] {
    let mut classes = [Class::Symbol; 256];
    let mut index = 0;
    let mut byte = 0u8;
    while index < classes.len() {
        if byte == b'\n' {
            classes[index] = Class::Newline;
        } else if byte.is_ascii_whitespace() {
            classes[index] = Class::Space;
        } else if byte.is_ascii_digit() {
            classes[index] = Class::Digit;
        } else if byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$') || byte >= 0x80 {
            classes[index] = Class::Word;
        }
        index += 1;
        byte = byte.wrapping_add(1);
    }
    classes
}

fn class(byte: u8) -> Class {
    CLASSES[usize::from(byte)]
}

#[derive(Default)]
pub(crate) struct Tokens {
    pub(crate) list: Vec<Token>,
    pub(crate) interner: Interner,
    pub(crate) has_unread_code: bool,
    starts_line: bool,
}

impl Tokens {
    pub(crate) fn read(&mut self, syntax: &Syntax, source: &[u8], spans: &[Span]) {
        self.list.clear();
        self.interner.forget_added();
        self.has_unread_code = false;
        self.starts_line = true;
        let is_python = syntax.grammar == Grammar::Python;
        let mut at = 0;
        for span in spans {
            self.code(&source[..span.start], at);
            if span.kind == Kind::String {
                if is_python {
                    self.python_string(source, span.start, span.end);
                } else {
                    self.push(Code::STRING, span.start, span.end);
                }
            }
            at = span.end;
        }
        self.code(source, at);
    }

    pub(crate) fn push(&mut self, code: Code, start: usize, end: usize) {
        let narrow = |offset: usize| u32::try_from(offset).unwrap_or(u32::MAX);
        self.list.push(Token {
            start: narrow(start),
            end: narrow(end),
            code: code.0 | if self.starts_line { STARTS_LINE } else { 0 },
        });
        self.starts_line = false;
    }

    fn python_string(&mut self, source: &[u8], start: usize, end: usize) {
        let prefix = self
            .list
            .last()
            .filter(|word| word.end() == start && fstring::is_prefix(word.text(source)))
            .copied();
        let Some(prefix) = prefix else {
            self.push(Code::STRING, start, end);
            return;
        };
        self.list.pop();
        self.starts_line = prefix.starts_line();
        fstring::read(self, source, prefix.start()..end, start - prefix.start(), 0);
    }

    pub(crate) fn code(&mut self, source: &[u8], from: usize) {
        let mut at = from;
        while let Some(&byte) = source.get(at) {
            match class(byte) {
                Class::Space => at += 1,
                Class::Newline => {
                    self.starts_line = true;
                    at += 1;
                }
                Class::Symbol => at = self.symbol(source, at),
                Class::Word | Class::Digit => at = self.word(source, at),
            }
        }
    }

    #[inline]
    pub(crate) fn word(&mut self, source: &[u8], start: usize) -> usize {
        let end = word_end(source, start);
        if class(source[start]) == Class::Digit {
            let end = number_end(source, start, end);
            self.push(Code::NUMBER, start, end);
            return end;
        }
        let code = self.interner.intern(&source[start..end]);
        self.push(code, start, end);
        end
    }

    #[inline]
    pub(crate) fn symbol(&mut self, source: &[u8], at: usize) -> usize {
        let first = source[at];
        let following = |distance: usize| source.get(at + distance).copied().unwrap_or(0);
        let (code, length) = match (first, following(1)) {
            (b'\\', b'\n') => return at + 2,
            (b'\\', b'\r') if following(2) == b'\n' => return at + 3,
            (b'-' | b'=', b'>') => (Code::ARROW, 2),
            (b'<', b'<') if following(2) == b'=' => (Code::UPDATE, 3),
            (b'>', b'>') if following(2) == b'=' => (Code::UPDATE, 3),
            (b'*', b'*') if following(2) == b'=' => (Code::UPDATE, 3),
            (b'/', b'/') if following(2) == b'=' => (Code::UPDATE, 3),
            (b'=', b'=') if following(2) == b'=' => (Code::STRICT_EQUAL, 3),
            (b'!', b'=') if following(2) == b'=' => (Code::STRICT_NOT_EQUAL, 3),
            (b'=', b'=') => (Code::EQUAL, 2),
            (b'!', b'=') => (Code::NOT_EQUAL, 2),
            (b'<', b'=') => (Code::AT_MOST, 2),
            (b'>', b'=') => (Code::AT_LEAST, 2),
            (b':', b'=') => (Code::WALRUS, 2),
            (b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^' | b'@', b'=') => {
                (Code::UPDATE, 2)
            }
            _ => (Code::symbol(first), 1),
        };
        self.push(code, at, at + length);
        at + length
    }
}

#[inline]
fn word_end(source: &[u8], start: usize) -> usize {
    let mut end = start;
    while source
        .get(end)
        .is_some_and(|&byte| matches!(class(byte), Class::Word | Class::Digit))
    {
        end += 1;
    }
    end
}

fn number_end(source: &[u8], start: usize, integer_end: usize) -> usize {
    let mut end = integer_end;
    let is_letter = |at: usize| {
        source
            .get(at)
            .is_some_and(|&byte| class(byte) == Class::Word)
    };
    if source.get(end) == Some(&b'.') && source.get(end + 1) != Some(&b'.') && !is_letter(end + 1) {
        end = word_end(source, end + 1);
    }
    let is_hexadecimal = matches!(source.get(start + 1), Some(b'x' | b'X'));
    let has_exponent = matches!(source[end - 1], b'e' | b'E') && !is_hexadecimal;
    if has_exponent && matches!(source.get(end), Some(b'+' | b'-')) {
        end = word_end(source, end + 1);
    }
    end
}
