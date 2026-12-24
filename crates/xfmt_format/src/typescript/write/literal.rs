use memchr::{memchr, memchr2, memchr2_iter};

use super::{
    super::node::{Kind, NONE},
    Writer,
};

/// How many digits a number can have before reading it may round it.
const MOST_EXACT_DIGITS: usize = 15;

impl Writer<'_> {
    pub(super) fn string(&mut self, start: u32, end: u32) {
        let raw = self.slice(start, end);
        let quote = raw[0];
        let content = &raw[1..raw.len() - 1];
        if quote == self.quote && memchr(quote, content).is_none() {
            return self.doc.long_text(self.source, start, end);
        }
        let (double, single) = count_quotes(content);
        let preferred = match self.quote {
            b'"' if double > single => b'\'',
            b'\'' if single > double => b'"',
            usual => usual,
        };
        if preferred == quote {
            return self.doc.long_text(self.source, start, end);
        }
        if memchr(b'\n', content).is_some() {
            self.doc.break_parent();
        }
        self.doc.scratch(|text| requote(content, preferred, text));
    }

    pub(super) fn directive(&mut self, id: u32) {
        let node = self.tree.get(id);
        let raw = self.text_of(id);
        let content = &raw[1..raw.len() - 1];
        if memchr2(b'"', b'\'', content).is_some() || raw[0] == b'"' {
            return self.doc.long_text(self.source, node.start, node.end);
        }
        self.word("\"");
        self.doc
            .long_text(self.source, node.start + 1, node.end - 1);
        self.word("\"");
    }

    /// Writes the string value of a JSX attribute, which has no escapes.
    pub(super) fn attribute_string(&mut self, start: u32, end: u32) {
        let raw = self.slice(start, end);
        if raw[0] == b'"' || memchr(b'"', raw).is_some() {
            return self.doc.long_text(self.source, start, end);
        }
        self.word("\"");
        self.doc.long_text(self.source, start + 1, end - 1);
        self.word("\"");
    }

    /// Writes a regular expression with its flags in alphabetical order.
    pub(super) fn regex(&mut self, start: u32, end: u32) {
        let raw = self.slice(start, end);
        let flags = memchr::memrchr(b'/', raw).map_or(raw.len(), |slash| slash + 1);
        if raw[flags..].is_sorted() {
            return self.doc.text(self.source, start, end);
        }
        self.doc.scratch(|text| {
            text.extend_from_slice(raw);
            let flags = text.len() - raw.len() + flags;
            text[flags..].sort_unstable();
        });
    }

    pub(super) fn number(&mut self, start: u32, end: u32) {
        let raw = self.slice(start, end);
        let is_plain = raw
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b'_');
        if is_plain {
            return self.doc.text(self.source, start, end);
        }
        let mut text = Vec::with_capacity(raw.len() + 1);
        normalize_number(raw, &mut text);
        if text == raw {
            self.doc.text(self.source, start, end);
        } else {
            self.doc.scratch(|out| out.extend_from_slice(&text));
        }
    }

    /// Writes the name of a member, without quotes when it does not need them.
    pub(super) fn key(&mut self, id: u32, is_computed: bool) {
        if is_computed {
            self.word("[");
            self.node(id);
            self.word("]");
            return;
        }
        let node = self.get(id);
        if node.kind != Kind::String {
            return self.node(id);
        }
        if self.has_comment_before(node.start) {
            self.leading(node.start);
        }
        let content = self.slice(node.start + 1, node.end - 1);
        let is_script_number = self.is_script && is_simple_number(content);
        if is_identifier(content) || is_script_number {
            self.doc.text(self.source, node.start + 1, node.end - 1);
        } else {
            self.string(node.start, node.end);
        }
    }

    pub(super) fn is_require(&self, id: u32) -> bool {
        id != NONE && self.is(id, Kind::Name) && self.text_of(id) == b"require"
    }
}

fn count_quotes(content: &[u8]) -> (usize, usize) {
    let double = memchr2_iter(b'"', b'\'', content)
        .filter(|&at| content[at] == b'"')
        .count();
    let all = memchr2_iter(b'"', b'\'', content).count();
    (double, all - double)
}

/// Rewrites the inside of a string for other quotes around it.
pub(crate) fn requote(content: &[u8], quote: u8, out: &mut Vec<u8>) {
    out.push(quote);
    if memchr2(b'\\', quote, content).is_none() {
        out.extend_from_slice(content);
        out.push(quote);
        return;
    }
    let mut at = 0;
    while let Some(&byte) = content.get(at) {
        at += 1;
        if byte == b'\\' {
            let escaped = content.get(at).copied().unwrap_or(b'\\');
            at += 1;
            if escaped == quote || !matches!(escaped, b'"' | b'\'') {
                out.push(b'\\');
            }
            out.push(escaped);
        } else {
            if byte == quote {
                out.push(b'\\');
            }
            out.push(byte);
        }
    }
    out.push(quote);
}

pub(crate) fn normalize_number(raw: &[u8], out: &mut Vec<u8>) {
    let is_based = raw.len() > 1
        && raw[0] == b'0'
        && raw[1].is_ascii_alphabetic()
        && raw[1] != b'e'
        && raw[1] != b'E';
    if is_based {
        out.extend(raw.iter().map(u8::to_ascii_lowercase));
        return;
    }
    let exponent_at = memchr2(b'e', b'E', raw).unwrap_or(raw.len());
    let (mantissa, exponent) = raw.split_at(exponent_at);
    match memchr(b'.', mantissa) {
        None => out.extend_from_slice(mantissa),
        Some(dot) => {
            let (whole, fraction) = (&mantissa[..dot], &mantissa[dot + 1..]);
            out.extend_from_slice(if whole.is_empty() { b"0" } else { whole });
            let kept = fraction
                .iter()
                .rposition(|byte| !matches!(byte, b'0' | b'_'))
                .map_or(0, |last| last + 1);
            if !fraction.is_empty() {
                out.push(b'.');
                out.extend_from_slice(if kept == 0 { b"0" } else { &fraction[..kept] });
            }
        }
    }
    if exponent.is_empty() {
        return;
    }
    let digits = &exponent[1..];
    let (sign, digits) = match digits.first() {
        Some(b'+') => (&b""[..], &digits[1..]),
        Some(b'-') => (&b"-"[..], &digits[1..]),
        _ => (&b""[..], digits),
    };
    let zeros = digits.iter().take_while(|&&byte| byte == b'0').count();
    if zeros < digits.len() {
        out.push(b'e');
        out.extend_from_slice(sign);
        out.extend_from_slice(&digits[zeros..]);
    }
}

pub(crate) fn is_identifier(text: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(text) else {
        return false;
    };
    let mut letters = text.chars();
    let is_start = |letter: char| letter.is_alphabetic() || matches!(letter, '_' | '$');
    letters.next().is_some_and(is_start)
        && letters.all(|letter| is_start(letter) || letter.is_numeric() && letter.is_ascii())
}

/// Whether a number read from this text and written back is the same text.
fn is_simple_number(text: &[u8]) -> bool {
    let point = memchr::memchr(b'.', text);
    let (whole, fraction) = text.split_at(point.unwrap_or(text.len()));
    let is_whole = !whole.is_empty()
        && whole.iter().all(u8::is_ascii_digit)
        && (whole.len() == 1 || whole[0] != b'0');
    let is_fraction = match fraction {
        [] => true,
        [_, digits @ ..] => {
            digits.iter().all(u8::is_ascii_digit)
                && digits.last().is_some_and(|&digit| digit != b'0')
                && !digits.starts_with(b"000000")
        }
    };
    is_whole && is_fraction && text.len() <= MOST_EXACT_DIGITS
}
