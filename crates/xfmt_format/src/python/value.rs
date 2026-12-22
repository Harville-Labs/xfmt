use memchr::{memchr, memchr2};

use super::{fstring, strings::Prefix};

/// Marks a replacement field. The byte cannot occur in UTF-8 text.
const FIELD: u8 = 0xFF;

const MAX_FIELD_DEPTH: usize = 4;

/// Reduces adjacent string literals to a form that is equal exactly when their values are. The
/// formatter's own string code is not used, so that a mistake there shows up as a difference.
pub(super) fn of_strings<'a>(texts: impl IntoIterator<Item = &'a [u8]>, out: &mut Vec<u8>) {
    out.clear();
    for text in texts {
        let Some(quote) = memchr2(b'"', b'\'', text) else {
            return out.extend_from_slice(text);
        };
        let kinds = Prefix::of(&text[..quote]);
        if out.is_empty() {
            out.push(if kinds.bytes { b'b' } else { b's' });
        }
        let quoted = &text[quote..];
        let is_triple = quoted.len() >= 6 && quoted[1] == quoted[0] && quoted[2] == quoted[0];
        let marks = if is_triple { 3 } else { 1 };
        literal(&quoted[marks..quoted.len() - marks], kinds, out);
    }
}

fn literal(body: &[u8], kinds: Prefix, out: &mut Vec<u8>) {
    let mut at = 0;
    while let Some(&byte) = body.get(at) {
        let next = body.get(at + 1).copied();
        match byte {
            b'\\' if kinds.raw => {
                out.extend_from_slice(b"\\\\");
                if let Some(quote @ (b'"' | b'\'')) = next {
                    out.push(quote);
                    at += 1;
                }
            }
            b'\\' => {
                at = escape(body, at, kinds, out);
                continue;
            }
            b'{' | b'}' if kinds.fields && next == Some(byte) => {
                out.push(byte);
                at += 1;
            }
            b'{' if kinds.fields => {
                let end = fstring::field_end(body, at).unwrap_or(body.len());
                out.push(FIELD);
                field(&body[at..end], 0, out);
                out.push(FIELD);
                at = end;
                continue;
            }
            _ => out.push(byte),
        }
        at += 1;
    }
}

fn escape(body: &[u8], at: usize, kinds: Prefix, out: &mut Vec<u8>) -> usize {
    let Some(&kind) = body.get(at + 1) else {
        out.push(b'\\');
        return at + 1;
    };
    let start = at + 2;
    if matches!(kind, b'"' | b'\'') {
        out.push(kind);
        return start;
    }
    if kind == b'{' && kinds.fields {
        out.extend_from_slice(b"\\\\");
        return at + 1;
    }
    out.extend_from_slice(&[b'\\', kind]);
    let rest = &body[start..];
    let length = match kind {
        b'x' => 2,
        b'u' if !kinds.bytes => 4,
        b'U' if !kinds.bytes => 8,
        b'N' if !kinds.bytes => memchr(b'}', rest).map_or(0, |close| close + 1),
        b'0'..=b'7' => {
            let digits = rest.iter().take(2);
            digits
                .take_while(|byte| matches!(byte, b'0'..=b'7'))
                .count()
        }
        _ => 0,
    };
    let end = (start + length).min(body.len());
    out.extend(body[start..end].iter().map(u8::to_ascii_lowercase));
    if matches!(kind, b'0'..=b'7') {
        out.push(FIELD - 1);
    }
    end
}

/// Copies a replacement field without its spaces, except between words, and with one kind of
/// quote. A format specification, and a field that prints its own source with `=`, stay as they
/// are because their spaces count.
fn field(text: &[u8], depth: usize, out: &mut Vec<u8>) {
    let (code, specification) = text.split_at(code_length(text));
    let shown = code.strip_suffix(b"}").unwrap_or(code).trim_ascii_end();
    let shown = shown.strip_suffix(b"!r").unwrap_or(shown).trim_ascii_end();
    if shown.ends_with(b"=") {
        out.extend_from_slice(text);
        return;
    }
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80;
    let mut has_gap = false;
    let mut in_number = false;
    for (at, &byte) in code.iter().enumerate() {
        if byte.is_ascii_whitespace() {
            has_gap = true;
            continue;
        }
        let splits_words =
            has_gap && is_word(byte) && out.last().is_some_and(|&last| is_word(last));
        if splits_words {
            out.push(b' ');
        }
        let has_digit = code.get(at + 1).is_some_and(u8::is_ascii_digit);
        if byte == b'.' && (in_number && !has_gap) != has_digit {
            out.extend_from_slice(if has_digit { b"0." } else { b".0" });
            in_number = true;
            continue;
        }
        let starts_word = has_gap || !out.last().is_some_and(|&last| is_word(last));
        in_number = is_word(byte)
            && if starts_word {
                byte.is_ascii_digit()
            } else {
                in_number
            };
        has_gap = false;
        out.push(match byte {
            b'\'' => b'"',
            _ if in_number => byte.to_ascii_lowercase(),
            _ => byte,
        });
    }
    format_specification(specification, depth, out);
}

/// Copies a format specification, whose own fields follow the rules of `field`.
fn format_specification(text: &[u8], depth: usize, out: &mut Vec<u8>) {
    let mut at = 0;
    while let Some(open) = memchr(b'{', &text[at..]).filter(|_| depth < MAX_FIELD_DEPTH) {
        let open = at + open;
        let end = fstring::field_end(text, open).unwrap_or(text.len());
        out.extend_from_slice(&text[at..open]);
        field(&text[open..end], depth + 1, out);
        at = end;
    }
    out.extend_from_slice(&text[at..]);
}

/// Returns the length of a replacement field up to its format specification.
fn code_length(field: &[u8]) -> usize {
    let mut depth = 0;
    let mut quote = None;
    for (at, &byte) in field.iter().enumerate() {
        match (byte, quote) {
            (_, Some(open)) => quote = Some(open).filter(|&open| open != byte),
            (b'"' | b'\'', None) => quote = Some(byte),
            (b'(' | b'[' | b'{', None) => depth += 1,
            (b')' | b']' | b'}', None) => depth -= 1,
            (b':', None) if depth == 1 => return at,
            _ => {}
        }
    }
    field.len()
}

/// Whether two number literals have the same value, given that only case, a `+` in the
/// exponent and zeros around the point may differ.
pub(super) fn is_same_number(left: &[u8], right: &[u8]) -> bool {
    significant_digits(left).eq(significant_digits(right))
}

fn significant_digits(text: &[u8]) -> impl Iterator<Item = u8> + '_ {
    let has_digit = |at: Option<usize>| {
        at.and_then(|at| text.get(at))
            .is_some_and(u8::is_ascii_digit)
    };
    text.iter().enumerate().flat_map(move |(at, &byte)| {
        let lower = byte.to_ascii_lowercase();
        let zero = Some(b'0');
        match lower {
            b'+' => [None, None, None],
            b'.' => [
                zero.filter(|_| !has_digit(at.checked_sub(1))),
                Some(b'.'),
                zero.filter(|_| !has_digit(Some(at + 1))),
            ],
            _ => [Some(lower), None, None],
        }
        .into_iter()
        .flatten()
    })
}
