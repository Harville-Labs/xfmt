use memchr::{memchr, memchr2, memmem};

use super::class::{CLASSES, ENDS_BASIC, ENDS_LITERAL, KEY, WORD};
use crate::Unformattable;

/// Reads the parts of a TOML file in order.
#[derive(Debug, Clone, Copy)]
pub(super) struct Reader<'a> {
    pub(super) source: &'a [u8],
    pub(super) at: usize,
}

/// The whitespace in front of something.
#[derive(Debug, Clone, Copy)]
pub(super) struct Gap {
    pub(super) newlines: usize,
}

impl Gap {
    pub(super) fn blank_lines(self) -> usize {
        self.newlines.saturating_sub(1)
    }
}

impl<'a> Reader<'a> {
    pub(super) fn peek(&self) -> Option<u8> {
        self.source.get(self.at).copied()
    }

    pub(super) fn fail<T>(&self, reason: &'static str) -> Result<T, Unformattable> {
        Err(Unformattable {
            offset: self.at,
            reason,
        })
    }

    pub(super) fn eat(&mut self, byte: u8) -> bool {
        let is_next = self.peek() == Some(byte);
        self.at += usize::from(is_next);
        is_next
    }

    pub(super) fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.at += 1;
        }
    }

    pub(super) fn skip_gap(&mut self) -> Gap {
        let mut newlines = 0;
        while let Some(byte @ (b' ' | b'\t' | b'\n')) = self.peek() {
            newlines += usize::from(byte == b'\n');
            self.at += 1;
        }
        Gap { newlines }
    }

    /// Reads to the end of the line, without the spaces that end it.
    pub(super) fn comment(&mut self) -> &'a [u8] {
        let rest = &self.source[self.at..];
        let end = memchr(b'\n', rest).unwrap_or(rest.len());
        self.at += end;
        rest[..end].trim_ascii_end()
    }

    /// Reads a string, a number, a date or a boolean.
    pub(super) fn scalar(&mut self) -> Result<&'a [u8], Unformattable> {
        if matches!(self.peek(), Some(b'"' | b'\'')) {
            return self.string(true);
        }
        let start = self.at;
        self.skip_class(WORD);
        if self.at == start {
            return self.fail("a value is missing or is not valid TOML");
        }
        let word = &self.source[start..self.at];
        let is_date = word.len() == 10 && word[4] == b'-' && word[7] == b'-';
        let has_time = matches!(self.source.get(self.at..), Some([b' ', b'0'..=b'9', ..]));
        if is_date && has_time {
            self.at += 1;
            self.skip_class(WORD);
        }
        Ok(&self.source[start..self.at])
    }

    /// Reads one part of a dotted key.
    pub(super) fn key_part(&mut self) -> Result<&'a [u8], Unformattable> {
        if matches!(self.peek(), Some(b'"' | b'\'')) {
            return self.string(false);
        }
        let start = self.at;
        self.skip_class(KEY);
        if self.at == start {
            return self.fail("a key is missing or is not valid TOML");
        }
        Ok(&self.source[start..self.at])
    }

    pub(super) fn skip_class(&mut self, class: u8) {
        let rest = &self.source[self.at..];
        let is_other = |&byte: &u8| CLASSES[usize::from(byte)] & class == 0;
        self.at += rest.iter().position(is_other).unwrap_or(rest.len());
    }

    fn string(&mut self, can_span_lines: bool) -> Result<&'a [u8], Unformattable> {
        let rest = &self.source[self.at..];
        let quote = rest[0];
        let is_long = can_span_lines && rest.len() > 2 && rest[1] == quote && rest[2] == quote;
        let end = if is_long {
            long_string_end(rest, quote)
        } else {
            short_string_end(rest, quote)
        };
        let Some(end) = end else {
            return self.fail("a string is not closed");
        };
        self.at += end;
        Ok(&rest[..end])
    }
}

fn short_string_end(text: &[u8], quote: u8) -> Option<usize> {
    let class = if quote == b'"' {
        ENDS_BASIC
    } else {
        ENDS_LITERAL
    };
    let mut at = 1;
    loop {
        let rest = text.get(at..)?;
        at += rest
            .iter()
            .position(|&byte| CLASSES[usize::from(byte)] & class != 0)?;
        match text[at] {
            b'\\' if text.get(at + 1) != Some(&b'\n') => at += 2,
            byte if byte == quote => return Some(at + 1),
            _ => return None,
        }
    }
}

fn long_string_end(text: &[u8], quote: u8) -> Option<usize> {
    let delimiter = [quote; 3];
    let mut at = 3;
    let close = loop {
        let rest = text.get(at..)?;
        let next = if quote == b'"' {
            memchr2(quote, b'\\', rest)?
        } else {
            memmem::find(rest, &delimiter)?
        };
        at += next;
        if text[at..].starts_with(&delimiter) {
            break at + 3;
        }
        at += if text[at] == b'\\' { 2 } else { 1 };
    };
    let extra = text[close..].iter().take(2);
    Some(close + extra.take_while(|&&byte| byte == quote).count())
}
