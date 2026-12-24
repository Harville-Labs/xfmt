use std::ops::Range;

use super::text::{is_blank, trimmed};

/// The parts of `a as b, index (key)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EachHead {
    pub(super) list: Range<usize>,
    pub(super) item: Option<Range<usize>>,
    pub(super) index: Option<Range<usize>>,
    pub(super) key: Option<Range<usize>>,
}

impl EachHead {
    pub(super) fn read(source: &[u8], inner: Range<usize>) -> Self {
        let last_word = last_word(source, inner.clone(), b"as");
        let Some(word) = last_word else {
            let comma = outer_bytes(source, inner.clone())
                .filter(|&(_, byte)| byte == b',')
                .last();
            let index = comma.map(|(at, _)| trimmed(source, at + 1..inner.end));
            let list_end = comma.map_or(inner.end, |(at, _)| at);
            return Self {
                list: trimmed(source, inner.start..list_end),
                item: None,
                index,
                key: None,
            };
        };
        let rest = trimmed(source, word.end..inner.end);
        let key_start = outer_bytes(source, rest.clone())
            .find(|&(at, byte)| byte == b'(' && at > rest.start)
            .map(|(at, _)| at)
            .filter(|_| source[..rest.end].ends_with(b")"));
        let key = key_start.map(|start| start + 1..rest.end - 1);
        let before_key = rest.start..key_start.unwrap_or(rest.end);
        let comma = outer_bytes(source, before_key.clone()).find(|&(_, byte)| byte == b',');
        let index = comma.map(|(at, _)| trimmed(source, at + 1..before_key.end));
        let item_end = comma.map_or(before_key.end, |(at, _)| at);
        Self {
            list: trimmed(source, inner.start..word.start),
            item: Some(trimmed(source, before_key.start..item_end)),
            index: index.filter(|index| !is_blank(&source[index.clone()])),
            key,
        }
    }
}

/// The first place outside brackets and strings where `word` stands alone.
pub(super) fn find_word(source: &[u8], range: Range<usize>, word: &[u8]) -> Option<Range<usize>> {
    outer_words(source, range, word).next()
}

fn last_word(source: &[u8], range: Range<usize>, word: &[u8]) -> Option<Range<usize>> {
    outer_words(source, range, word).last()
}

fn outer_words(
    source: &[u8],
    range: Range<usize>,
    word: &[u8],
) -> impl Iterator<Item = Range<usize>> {
    let is_apart = |byte: Option<&u8>| {
        byte.is_none_or(|&byte| {
            byte.is_ascii_whitespace() || matches!(byte, b'{' | b'}' | b'[' | b']' | b')' | b'"')
        })
    };
    outer_bytes(source, range.clone()).filter_map(move |(at, _)| {
        let end = at + word.len();
        let is_word = at > range.start
            && source[at..range.end].starts_with(word)
            && is_apart(source.get(at - 1))
            && is_apart(source[..range.end].get(end));
        is_word.then_some(at..end)
    })
}

/// The bytes outside brackets, strings and comments, with the brackets themselves.
fn outer_bytes(source: &[u8], range: Range<usize>) -> impl Iterator<Item = (usize, u8)> {
    let text = &source[..range.end];
    let mut at = range.start;
    let mut depth = 0usize;
    std::iter::from_fn(move || {
        while let Some(&byte) = text.get(at) {
            let start = at;
            at += 1;
            match byte {
                b'"' | b'\'' | b'`' => at = string_end(text, start),
                b'/' if text.get(at) == Some(&b'*') => {
                    let end = memchr::memmem::find(&text[start + 2..], b"*/");
                    at = end.map_or(text.len(), |end| start + 2 + end + 2);
                    continue;
                }
                b'(' | b'[' | b'{' => {
                    depth += 1;
                    if depth > 1 {
                        continue;
                    }
                }
                b')' | b']' | b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            let is_opening = matches!(byte, b'(' | b'[' | b'{');
            if depth == 0 || is_opening {
                return Some((start, byte));
            }
        }
        None
    })
}

fn string_end(text: &[u8], start: usize) -> usize {
    let mut at = start + 1;
    while let Some(&byte) = text.get(at) {
        match byte {
            b'\\' => at += 1,
            _ if byte == text[start] => return at + 1,
            _ => {}
        }
        at += 1;
    }
    text.len()
}
