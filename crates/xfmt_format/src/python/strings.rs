use memchr::{memchr, memchr2, memmem};
use xfmt_layout::Doc;

use super::{fstring, lex::Unit, token::Token};
use crate::Unformattable;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Prefix {
    pub(crate) raw: bool,
    pub(crate) bytes: bool,
    pub(crate) fields: bool,
}

impl Prefix {
    pub(crate) fn of(text: &[u8]) -> Self {
        let has = |lower: u8| text.iter().any(|byte| byte.to_ascii_lowercase() == lower);
        Self {
            raw: has(b'r'),
            bytes: has(b'b'),
            fields: has(b'f') || has(b't'),
        }
    }
}

pub(crate) fn normalize_number(text: &[u8], unit: &mut Unit, doc: &mut Doc) {
    let based = matches!(text, [b'0', b'x' | b'X' | b'b' | b'B' | b'o' | b'O', ..]);
    let hex = matches!(text, [b'0', b'x' | b'X', ..]);
    let wanted = |(index, byte): (usize, &u8)| {
        if hex && index >= 2 {
            byte.to_ascii_uppercase()
        } else if based || matches!(byte, b'E' | b'J' | b'X') {
            byte.to_ascii_lowercase()
        } else {
            *byte
        }
    };
    let dot = memchr(b'.', text);
    let no_fraction = dot.filter(|&dot| !text.get(dot + 1).is_some_and(u8::is_ascii_digit));
    let is_plus = |&(index, byte): &(usize, &u8)| {
        !based && *byte == b'+' && matches!(text[index - 1], b'e' | b'E')
    };
    let is_tidy = text
        .iter()
        .enumerate()
        .all(|pair| !is_plus(&pair) && wanted(pair) == *pair.1);
    if is_tidy && dot != Some(0) && no_fraction.is_none() {
        return;
    }
    if let Some(token) = unit.tokens.last_mut() {
        write_scratch(token, doc, |out| {
            if dot == Some(0) {
                out.push(b'0');
            }
            for (index, byte) in text.iter().enumerate().filter(|pair| !is_plus(pair)) {
                out.push(wanted((index, byte)));
                if no_fraction == Some(index) {
                    out.push(b'0');
                }
            }
        });
        token.width = token.text_end - token.text_start;
    }
}

fn write_scratch(token: &mut Token, doc: &mut Doc, write: impl FnOnce(&mut Vec<u8>)) {
    let out = doc.scratch();
    let start = out.len();
    write(out);
    token.scratch = true;
    token.text_start = start as u32;
    token.text_end = out.len() as u32;
}

/// Gives a string double quotes, a lower-case prefix and tidy escapes when that cannot change
/// its value.
pub(crate) fn normalize(
    source: &[u8],
    prefix_length: usize,
    marks: usize,
    token: &mut Token,
    doc: &mut Doc,
) -> Result<(), Unformattable> {
    let text = token.source(source);
    let (prefix, quoted) = text.split_at(prefix_length);
    let body = &quoted[marks..quoted.len() - marks];
    let quote = quoted[0];
    let kinds = Prefix::of(prefix);
    let plain_prefix = match prefix {
        [first] => !matches!(first, b'u' | b'U' | b'B' | b'F' | b'T'),
        [first, second] => {
            matches!(first, b'r' | b'R') && matches!(second, b'b' | b'f' | b't')
        }
        _ => true,
    };
    let has_fields = kinds.fields && memchr(b'{', body).is_some();
    let has_escape = memchr(b'\\', body).is_some();
    if quote == b'"' && plain_prefix && !has_escape && !has_fields {
        return Ok(());
    }
    write_scratch(token, doc, |out| {
        write_prefix(prefix, out);
        let start = out.len();
        let wanted = choose_quote(body, quote, marks, kinds);
        if write_quoted(body, quote, wanted, marks, kinds, out) {
            return;
        }
        out.truncate(start);
        if !write_quoted(body, quote, quote, marks, kinds, out) {
            out.truncate(start);
            out.extend_from_slice(quoted);
        }
    });
    Ok(())
}

pub(crate) fn write_prefix(prefix: &[u8], out: &mut Vec<u8>) {
    out.extend(prefix.iter().filter(|byte| matches!(byte, b'r' | b'R')));
    out.extend(
        prefix
            .iter()
            .filter(|byte| !matches!(byte, b'u' | b'U' | b'r' | b'R'))
            .map(u8::to_ascii_lowercase),
    );
}

fn has_unescaped(body: &[u8], quote: u8) -> bool {
    let mut at = 0;
    while let Some(next) = memchr2(b'\\', quote, body.get(at..).unwrap_or_default()) {
        if body[at + next] == quote {
            return true;
        }
        at += next + 2;
    }
    false
}

fn choose_quote(body: &[u8], quote: u8, marks: usize, kinds: Prefix) -> u8 {
    if marks == 3 {
        let keeps = memmem::find(body, b"\"\"\"").is_some()
            || body.last() == Some(&b'"');
        return if keeps { quote } else { b'"' };
    }
    if kinds.raw && has_unescaped(body, b'"') {
        return quote;
    }
    if kinds.raw {
        return b'"';
    }
    let counts = count_quotes(body, kinds);
    counts.preferred()
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct QuoteCounts {
    pub(crate) single: usize,
    pub(crate) double: usize,
}

impl QuoteCounts {
    pub(crate) fn preferred(self) -> u8 {
        if self.double > self.single {
            b'\''
        } else {
            b'"'
        }
    }
}

/// Counts the quotes in a string's own text, leaving out f-string replacement fields.
pub(crate) fn count_quotes(body: &[u8], kinds: Prefix) -> QuoteCounts {
    let mut counts = QuoteCounts::default();
    let mut at = 0;
    while at < body.len() {
        match body[at] {
            b'\'' => counts.single += 1,
            b'"' => counts.double += 1,
            b'{' if kinds.fields => {
                if body.get(at + 1) == Some(&b'{') {
                    at += 1;
                } else if let Some(end) = fstring::field_end(body, at) {
                    at = end;
                    continue;
                }
            }
            _ => {}
        }
        at += 1;
    }
    counts
}

fn write_quoted(
    body: &[u8],
    quote: u8,
    wanted: u8,
    marks: usize,
    kinds: Prefix,
    out: &mut Vec<u8>,
) -> bool {
    out.extend(std::iter::repeat_n(wanted, marks));
    let written = write_body(body, quote, wanted, marks, kinds, out);
    out.extend(std::iter::repeat_n(wanted, marks));
    written
}

/// Writes the text between the quotes. Returns false when it cannot use the wanted quotes.
pub(crate) fn write_body(
    body: &[u8],
    quote: u8,
    wanted: u8,
    marks: usize,
    kinds: Prefix,
    out: &mut Vec<u8>,
) -> bool {
    if !kinds.fields {
        write_literal(body, wanted, marks, kinds, out);
        return true;
    }
    let mut start = 0;
    let mut at = 0;
    while let Some(brace) = memchr2(b'{', b'\\', &body[at..]).map(|offset| at + offset) {
        if body[brace] == b'\\' {
            at = escape_end(body, brace, kinds);
            continue;
        }
        if body.get(brace + 1) == Some(&b'{') {
            at = brace + 2;
            continue;
        }
        write_literal(&body[start..brace], wanted, marks, kinds, out);
        let Some(end) = fstring::field_end(body, brace) else {
            return false;
        };
        let context = fstring::Context {
            quote,
            wanted,
            marks,
        };
        if !fstring::write_field(&body[brace..end], context, out) {
            return false;
        }
        start = end;
        at = end;
    }
    write_literal(&body[start..], wanted, marks, kinds, out);
    true
}

fn escape_end(body: &[u8], at: usize, kinds: Prefix) -> usize {
    match body.get(at + 1) {
        Some(b'{') => at + 1,
        Some(b'N') if !kinds.raw && body.get(at + 2) == Some(&b'{') => {
            memchr(b'}', &body[at..]).map_or(body.len(), |close| at + close + 1)
        }
        _ => (at + 2).min(body.len()),
    }
}

fn write_literal(text: &[u8], wanted: u8, marks: usize, kinds: Prefix, out: &mut Vec<u8>) {
    let other = if wanted == b'"' { b'\'' } else { b'"' };
    let mut start = 0;
    let mut at = 0;
    while let Some(next) = memchr2(b'\\', wanted, &text[at..]).map(|offset| at + offset) {
        at = next + 1;
        if kinds.raw {
            at += usize::from(text[next] == b'\\');
        } else if text[next] == wanted {
            if marks == 1 {
                out.extend_from_slice(&text[start..next]);
                out.push(b'\\');
                start = next;
            }
        } else if text.get(at) == Some(&other) && marks == 1 {
            out.extend_from_slice(&text[start..next]);
            start = at;
            at += 1;
        } else {
            at += 1;
            let Some(length) = escape_length(text, next, kinds) else {
                continue;
            };
            let digits = at..(at + length).min(text.len());
            let upper = text[next + 1] == b'N';
            out.extend_from_slice(&text[start..digits.start]);
            out.extend(text[digits.clone()].iter().map(|byte| {
                if upper {
                    byte.to_ascii_uppercase()
                } else {
                    byte.to_ascii_lowercase()
                }
            }));
            start = digits.end;
            at = digits.end;
        }
        if at > text.len() {
            break;
        }
    }
    out.extend_from_slice(&text[start..]);
}

fn escape_length(text: &[u8], backslash: usize, kinds: Prefix) -> Option<usize> {
    let after = &text[(backslash + 2).min(text.len())..];
    let expected = match text.get(backslash + 1)? {
        b'x' => 2,
        b'u' if !kinds.bytes => 4,
        b'U' if !kinds.bytes => 8,
        b'N' if !kinds.bytes && after.first() == Some(&b'{') => {
            return memchr(b'}', after);
        }
        _ => return None,
    };
    let digits = after
        .iter()
        .take(expected)
        .take_while(|byte| byte.is_ascii_hexdigit())
        .count();
    (digits == expected).then_some(expected)
}
