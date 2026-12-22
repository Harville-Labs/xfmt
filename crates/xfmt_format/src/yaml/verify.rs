use memchr::memchr;

use super::{
    event::{Event, Kind},
    reader::{is_blank, line_end, quoted, skip_spaces},
    scalar::{header, trim_end},
};
use crate::Unformattable;

const CHANGED: &str =
    "the result would not have the same values and comments, which is a bug in xfmt";

/// Checks that two lists of events mean the same.
pub(super) fn same_events(
    source: &[u8],
    before: &[Event],
    out: &[u8],
    after: &[Event],
) -> Result<(), Unformattable> {
    for (index, event) in before.iter().enumerate() {
        let other = after.get(index);
        if !other.is_some_and(|other| is_same(source, event, out, other)) {
            return Err(Unformattable {
                offset: event.start as usize,
                reason: CHANGED,
            });
        }
    }
    if after.len() > before.len() {
        return Err(Unformattable {
            offset: source.len(),
            reason: CHANGED,
        });
    }
    Ok(())
}

fn is_same(source: &[u8], event: &Event, out: &[u8], other: &Event) -> bool {
    if (event.kind, event.opens) != (other.kind, other.opens) {
        return false;
    }
    if event.kind != Kind::Trailing && event.depth != other.depth {
        return false;
    }
    let (text, new) = (event.text(source), other.text(out));
    match event.kind {
        Kind::Scalar | Kind::Key => text == new || is_same_key(text, new),
        Kind::Block => is_same_block(text, event.column, new, other.column),
        Kind::Flow => text == new || is_same_flow(text, new),
        _ => text == new,
    }
}

fn is_same_key(mut text: &[u8], mut new: &[u8]) -> bool {
    while matches!(text.first(), Some(b'&' | b'!')) {
        let (end, new_end) = (word_length(text), word_length(new));
        if text[..end] != new[..new_end] {
            return false;
        }
        text = text[end..].trim_ascii_start();
        new = new[new_end..].trim_ascii_start();
    }
    is_same_scalar(text, new)
}

fn word_length(text: &[u8]) -> usize {
    text.iter()
        .position(|&byte| is_blank(Some(&byte)))
        .unwrap_or(text.len())
}

/// Compares scalars line by line, without the spaces around a line break.
fn is_same_scalar(text: &[u8], new: &[u8]) -> bool {
    let quote = |text: &[u8]| text.first().copied().filter(|byte| b"\"'".contains(byte));
    let (old_quote, new_quote) = (quote(text), quote(new));
    if old_quote.is_some() != new_quote.is_some() {
        return false;
    }
    let (text, new) = match old_quote {
        Some(_) if text.len() > 1 && new.len() > 1 => {
            (&text[1..text.len() - 1], &new[1..new.len() - 1])
        }
        _ => (text, new),
    };
    let (mut lines, mut new_lines) = (split_lines(text), split_lines(new));
    loop {
        match (lines.next(), new_lines.next()) {
            (None, None) => return true,
            (Some(line), Some(new_line)) => {
                let is_same = line == new_line
                    || (old_quote != new_quote
                        && characters(line, old_quote).eq(characters(new_line, new_quote)));
                if !is_same {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

fn split_lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let Some(end) = memchr(b'\n', text) else {
            rest = None;
            return Some(text);
        };
        rest = Some(&text[skip_spaces(text, end + 1)..]);
        Some(trim_end(&text[..end]))
    })
}

/// Reads a line of a quoted scalar. An escape gives two characters, except for `\"` and `''`.
fn characters(line: &[u8], quote: Option<u8>) -> impl Iterator<Item = (bool, u8)> {
    let mut at = 0;
    let mut is_escaped = false;
    std::iter::from_fn(move || {
        let byte = *line.get(at)?;
        at += 1;
        if std::mem::take(&mut is_escaped) {
            return Some((true, byte));
        }
        match (quote, byte, line.get(at)) {
            (Some(b'"'), b'\\', Some(b'"')) | (Some(b'\''), b'\'', Some(b'\'')) => {
                at += 1;
                Some((false, line[at - 1]))
            }
            (Some(b'"'), b'\\', _) => {
                is_escaped = true;
                Some((true, byte))
            }
            _ => Some((false, byte)),
        }
    })
}

fn is_same_block(text: &[u8], column: u32, new: &[u8], new_column: u32) -> bool {
    let (Ok(old), Ok(other)) = (header(text, 0), header(new, 0)) else {
        return false;
    };
    let has_same_header = text[0] == new[0]
        && old.chomping == other.chomping
        && old.comment == other.comment
        && (old.indentation > 0) == (other.indentation > 0);
    let mut lines = text[old.end..].split(|&byte| byte == b'\n');
    let mut new_lines = new[other.end..].split(|&byte| byte == b'\n');
    let content = |line: &'_ [u8], column: u32| line.len().max(column as usize) - column as usize;
    has_same_header
        && loop {
            match (lines.next(), new_lines.next()) {
                (None, None) => break true,
                (Some(line), Some(new_line)) => {
                    let (length, new_length) =
                        (content(line, column), content(new_line, new_column));
                    if line[line.len() - length..] != new_line[new_line.len() - new_length..] {
                        break false;
                    }
                }
                _ => break false,
            }
        }
}

/// Compares collections token by token. A comma before a closing bracket means nothing.
fn is_same_flow(text: &[u8], new: &[u8]) -> bool {
    let (mut old, mut new) = (FlowTokens::new(text), FlowTokens::new(new));
    loop {
        let (token, other) = (old.next(), new.next());
        let is_same = match (token, other) {
            (None, None) => return true,
            (Some((text, comma)), Some((other, new_comma))) => {
                comma == new_comma
                    && (text == other
                        || (text.first().is_some_and(|byte| b"\"'".contains(byte))
                            && is_same_joined(text, other)))
            }
            _ => false,
        };
        if !is_same {
            return false;
        }
    }
}

fn is_same_joined(text: &[u8], new: &[u8]) -> bool {
    let mut joined = Vec::with_capacity(text.len());
    for (index, line) in split_lines(text).enumerate() {
        if index > 0 {
            joined.push(b' ');
        }
        joined.extend_from_slice(line);
    }
    is_same_scalar(&joined, new)
}

struct FlowTokens<'a> {
    text: &'a [u8],
    at: usize,
    has_comma: bool,
}

impl<'a> FlowTokens<'a> {
    fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            at: 0,
            has_comma: false,
        }
    }

    /// Reads a bracket, a string, a comment or a word, and whether a comma comes before it.
    fn next(&mut self) -> Option<(&'a [u8], bool)> {
        loop {
            let byte = *self.text.get(self.at)?;
            if byte == b',' {
                self.has_comma = true;
            } else if !is_blank(Some(&byte)) {
                break;
            }
            self.at += 1;
        }
        let start = self.at;
        let byte = self.text[start];
        self.at = match byte {
            b'#' => {
                self.at = line_end(self.text, start);
                return Some((self.text[start..self.at].trim_ascii_end(), false));
            }
            b'[' | b']' | b'{' | b'}' | b':' => start + 1,
            b'"' | b'\'' => quoted(self.text, start).unwrap_or(self.text.len()),
            _ => {
                let is_end = |&byte: &u8| b" \t\n,[]{}:".contains(&byte);
                let rest = &self.text[start..];
                start + rest.iter().position(is_end).unwrap_or(rest.len())
            }
        };
        let has_comma = std::mem::take(&mut self.has_comma) && !matches!(byte, b']' | b'}');
        Some((&self.text[start..self.at], has_comma))
    }
}
