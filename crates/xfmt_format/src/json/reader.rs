use memchr::{memchr, memchr3, memmem};
use xfmt_syntax::Notation;

use crate::{TEMPLATE, Unformattable};

/// Reads the parts of a JSON file in order.
#[derive(Debug, Clone, Copy)]
pub(super) struct Reader<'a> {
    pub(super) source: &'a [u8],
    pub(super) at: usize,
    pub(super) notation: Notation,
}

impl<'a> Reader<'a> {
    pub(super) fn peek(&self) -> Option<u8> {
        self.source.get(self.at).copied()
    }

    pub(super) fn fail<T>(&self, reason: &'static str) -> Result<T, Unformattable> {
        Err(Unformattable {
            offset: self.at,
            reason: if self.is_at_placeholder() {
                TEMPLATE
            } else {
                reason
            },
        })
    }

    /// Whether something still has to fill in the text here, such as `{{ name }}` or `${name}`.
    fn is_at_placeholder(&self) -> bool {
        let rest = &self.source[self.at..];
        let follows_brace = self.source[..self.at].ends_with(b"{");
        (follows_brace && rest.starts_with(b"{") && memmem::find(rest, b"}}").is_some())
            || rest.starts_with(b"{%")
            || (follows_brace && rest.starts_with(b"%"))
            || rest.starts_with(b"<%")
            || rest.starts_with(b"${")
    }

    /// Skips whitespace and returns how many line breaks it held.
    pub(super) fn skip_space(&mut self) -> usize {
        let mut newlines = 0;
        while let Some(byte @ (b' ' | b'\n' | b'\t')) = self.peek() {
            newlines += usize::from(byte == b'\n');
            self.at += 1;
        }
        newlines
    }

    /// Whether a comma comes next that another item follows.
    pub(super) fn has_item_after_comma(mut self) -> bool {
        self.skip_space();
        if self.peek() != Some(b',') {
            return false;
        }
        self.at += 1;
        self.skip_space();
        !matches!(self.peek(), None | Some(b']' | b'}'))
    }

    /// Reads a comment, without the spaces that end a `//` one.
    pub(super) fn comment(&mut self) -> Result<&'a [u8], Unformattable> {
        let rest = &self.source[self.at..];
        if rest.starts_with(b"//") {
            let end = memchr(b'\n', rest).unwrap_or(rest.len());
            self.at += end;
            return Ok(rest[..end].trim_ascii_end());
        }
        if !rest.starts_with(b"/*") {
            return self.fail("a `/` starts neither a value nor a comment");
        }
        let Some(length) = memmem::find(&rest[2..], b"*/") else {
            return self.fail("a comment is not closed");
        };
        self.at += length + 4;
        Ok(&rest[..length + 4])
    }

    /// Reads a string, a number or a word such as `true`.
    pub(super) fn scalar(&mut self) -> Result<&'a [u8], Unformattable> {
        match self.peek() {
            Some(b'"') => self.string(b'"'),
            Some(b'\'') if self.notation == Notation::Json5 => self.string(b'\''),
            Some(b'\'') => self.fail("a string needs double quotes"),
            _ => {
                let word = self.word();
                if is_value(word, self.notation) {
                    self.at += word.len();
                    return Ok(word);
                }
                self.fail("a value is missing or is not valid JSON")
            }
        }
    }

    pub(super) fn key(&mut self) -> Result<&'a [u8], Unformattable> {
        match self.peek() {
            Some(b'"') => self.string(b'"'),
            Some(b'\'') if self.notation == Notation::Json5 => self.string(b'\''),
            _ => {
                let word = self.word();
                if self.notation == Notation::Json5 && is_identifier(word) {
                    self.at += word.len();
                    return Ok(word);
                }
                self.fail("a key is missing or has no double quotes")
            }
        }
    }

    pub(super) fn word(&self) -> &'a [u8] {
        let rest = &self.source[self.at..];
        let is_other = |byte: &u8| {
            !(byte.is_ascii_alphanumeric()
                || matches!(byte, b'+' | b'-' | b'.' | b'_' | b'$' | 0x80..))
        };
        &rest[..rest.iter().position(is_other).unwrap_or(rest.len())]
    }

    fn string(&mut self, quote: u8) -> Result<&'a [u8], Unformattable> {
        let rest = &self.source[self.at..];
        let mut end = 1;
        loop {
            let next = rest.get(end..).unwrap_or_default();
            let Some(length) = memchr3(quote, b'\\', b'\n', next) else {
                return self.fail("a string is not closed");
            };
            end += length;
            match rest[end] {
                b'\\' if self.notation == Notation::Json5 || rest.get(end + 1) != Some(&b'\n') => {
                    end += 2;
                }
                byte if byte == quote => break,
                _ => return self.fail("a string is not closed"),
            }
        }
        self.at += end + 1;
        Ok(&rest[..=end])
    }
}

pub(super) fn is_number(word: &[u8], notation: Notation) -> bool {
    let digits = word.strip_prefix(b"-").unwrap_or(word);
    if notation == Notation::Json5 {
        let digits = word.strip_prefix(b"+").unwrap_or(digits);
        let hex = digits.strip_prefix(b"0x").or(digits.strip_prefix(b"0X"));
        if let Some(hex) = hex {
            return !hex.is_empty() && hex.iter().all(u8::is_ascii_hexdigit);
        }
        return matches!(digits, b"Infinity" | b"NaN") || is_decimal(digits, true);
    }
    is_decimal(digits, false)
}

fn is_decimal(text: &[u8], can_leave_out_digits: bool) -> bool {
    let (whole, rest) = split_digits(text);
    let (fraction, rest) = match rest.strip_prefix(b".") {
        Some(rest) => {
            let (fraction, rest) = split_digits(rest);
            (Some(fraction), rest)
        }
        None => (None, rest),
    };
    let has_digits = if can_leave_out_digits {
        !whole.is_empty() || fraction.is_some_and(|digits| !digits.is_empty())
    } else {
        !whole.is_empty() && fraction.is_none_or(|digits| !digits.is_empty())
    };
    let has_leading_zero = whole.len() > 1 && whole[0] == b'0';
    has_digits && !has_leading_zero && is_exponent(rest)
}

fn split_digits(text: &[u8]) -> (&[u8], &[u8]) {
    let is_other = |byte: &u8| !byte.is_ascii_digit();
    text.split_at(text.iter().position(is_other).unwrap_or(text.len()))
}

fn is_exponent(text: &[u8]) -> bool {
    let Some((b'e' | b'E', power)) = text.split_first() else {
        return text.is_empty();
    };
    let digits = power.strip_prefix(b"-").or(power.strip_prefix(b"+"));
    let digits = digits.unwrap_or(power);
    !digits.is_empty() && digits.iter().all(u8::is_ascii_digit)
}

fn is_value(word: &[u8], notation: Notation) -> bool {
    matches!(word, b"true" | b"false" | b"null") || is_number(word, notation)
}

fn is_identifier(word: &[u8]) -> bool {
    word.first().is_some_and(|byte| !byte.is_ascii_digit())
        && !word.iter().any(|byte| matches!(byte, b'+' | b'-' | b'.'))
}
