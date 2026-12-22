use memchr::{memchr, memchr2, memchr3};

use crate::Unformattable;

/// Where a plain scalar stopped on its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    /// At a `:` that makes it a key.
    Colon,
    Comment,
    LineEnd,
}

pub(super) fn fail<T>(offset: usize, reason: &'static str) -> Result<T, Unformattable> {
    Err(Unformattable { offset, reason })
}

pub(super) fn is_blank(byte: Option<&u8>) -> bool {
    matches!(byte, None | Some(b' ' | b'\t' | b'\n'))
}

pub(super) fn line_end(source: &[u8], at: usize) -> usize {
    memchr(b'\n', &source[at..]).map_or(source.len(), |end| at + end)
}

pub(super) fn skip_spaces(source: &[u8], mut at: usize) -> usize {
    while matches!(source.get(at), Some(b' ' | b'\t')) {
        at += 1;
    }
    at
}

/// Finds the end of a word, such as a tag or an anchor.
pub(super) fn word_end(source: &[u8], at: usize) -> usize {
    let rest = &source[at..];
    rest.iter()
        .position(|&byte| matches!(byte, b' ' | b'\t' | b'\n'))
        .map_or(source.len(), |end| at + end)
}

/// Reads a plain scalar up to the end of its line. Returns its end, and where the reading stopped.
pub(super) fn plain(source: &[u8], start: usize) -> (usize, usize, Stop) {
    let mut at = start;
    let (end, stop) = loop {
        let Some(offset) = memchr3(b':', b'#', b'\n', &source[at..]) else {
            break (source.len(), Stop::LineEnd);
        };
        at += offset;
        match source[at] {
            b'\n' => break (at, Stop::LineEnd),
            b':' if is_blank(source.get(at + 1)) => break (at, Stop::Colon),
            b'#' if at > start && is_blank(source.get(at - 1)) => break (at, Stop::Comment),
            _ => at += 1,
        }
    };
    (start + source[start..end].trim_ascii_end().len(), end, stop)
}

/// Finds the end of a quoted scalar.
pub(super) fn quoted(source: &[u8], start: usize) -> Result<usize, Unformattable> {
    let quote = source[start];
    let mut at = start + 1;
    loop {
        let rest = source.get(at..).unwrap_or_default();
        let next = if quote == b'"' {
            memchr2(b'"', b'\\', rest)
        } else {
            memchr(b'\'', rest)
        };
        let Some(next) = next else {
            return fail(start, "a string is not closed");
        };
        at += next;
        match source[at] {
            b'\\' => at += 2,
            b'\'' if source.get(at + 1) == Some(&b'\'') => at += 2,
            _ => return Ok(at + 1),
        }
    }
}

/// Finds the end of a `[` or `{` collection.
pub(super) fn flow(source: &[u8], start: usize) -> Result<usize, Unformattable> {
    let mut depth = 0usize;
    let mut at = start;
    let mut starts_token = true;
    while let Some(&byte) = source.get(at) {
        match byte {
            b'[' | b'{' => depth += 1,
            b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(at + 1);
                }
            }
            b'"' | b'\'' if starts_token => {
                at = quoted(source, at)?;
                starts_token = false;
                continue;
            }
            b'#' if is_blank(source.get(at.wrapping_sub(1))) => {
                at = line_end(source, at);
                continue;
            }
            _ => {}
        }
        starts_token = match byte {
            b'[' | b'{' | b',' => true,
            b':' => starts_token || is_blank(source.get(at + 1)) || is_quote(source.get(at + 1)),
            b' ' | b'\t' | b'\n' => starts_token,
            _ => false,
        };
        at += 1;
    }
    fail(start, "a bracket is not closed")
}

fn is_quote(byte: Option<&u8>) -> bool {
    matches!(byte, Some(b'"' | b'\''))
}
