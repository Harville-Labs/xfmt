use memchr::{memchr, memchr_iter};

/// How the keys that matter start: `run`, `ref`, `script`, `uses`, `image` and `container`.
const STARTS: &[u8] = b"rsuic";

/// A line of YAML such as `- key: value`, read without its place in the document.
pub(super) struct Line<'a> {
    pub(super) key: &'a [u8],
    pub(super) value: &'a [u8],
    /// The column of the key, after any `- `.
    pub(super) indent: usize,
    pub(super) value_offset: usize,
}

/// Every line of the text, with the offset of its first byte.
pub(super) fn lines(source: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let ends = memchr_iter(b'\n', source).map(|newline| newline + 1);
    let mut start = 0;
    ends.chain([source.len()]).filter_map(move |end| {
        let line = (start, source.get(start..end)?);
        start = end;
        (!line.1.is_empty()).then_some(line)
    })
}

pub(super) fn indent(line: &[u8]) -> usize {
    line.iter().take_while(|&&byte| byte == b' ').count()
}

impl<'a> Line<'a> {
    pub(super) fn read(start: usize, line: &'a [u8]) -> Option<Self> {
        let mut at = indent(line);
        while line[at..].starts_with(b"- ") {
            at += 2 + indent(&line[at + 2..]);
        }
        let rest = &line[at..];
        if !rest.first().is_some_and(|first| STARTS.contains(first)) {
            return None;
        }
        let colon = memchr(b':', rest)?;
        let key = rest[..colon].trim_ascii();
        let is_key = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
        if key.is_empty() || !key.iter().all(is_key) {
            return None;
        }
        let value = &rest[colon + 1..];
        let padding = value.len() - value.trim_ascii_start().len();
        Some(Self {
            key,
            value: without_comment(value.trim_ascii()),
            indent: at,
            value_offset: start + at + colon + 1 + padding,
        })
    }

    /// The value without quotes around it.
    pub(super) fn plain(&self) -> &'a [u8] {
        unquoted(self.value)
    }
}

pub(super) fn without_comment(value: &[u8]) -> &[u8] {
    let comment = memchr_iter(b'#', value)
        .find(|&at| at > 0 && value[at - 1] == b' ')
        .unwrap_or(value.len());
    value[..comment].trim_ascii_end()
}

pub(super) fn key_and_value(text: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = memchr(b':', text)?;
    let value = &text[colon + 1..];
    if !value.is_empty() && !value.starts_with(b" ") {
        return None;
    }
    let key = unquoted(text[..colon].trim_ascii_end());
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || b"_-./".contains(byte);
    let is_key = !key.is_empty() && key.iter().all(is_name);
    is_key.then_some((key, value.trim_ascii()))
}

pub(super) fn unquoted(text: &[u8]) -> &[u8] {
    let inside = |quote: &[u8]| text.strip_prefix(quote)?.strip_suffix(quote);
    inside(b"\"").or_else(|| inside(b"'")).unwrap_or(text)
}

pub(super) fn without_anchor(value: &[u8]) -> &[u8] {
    if !value.starts_with(b"&") {
        return value;
    }
    let end = memchr(b' ', value).unwrap_or(value.len());
    value[end..].trim_ascii_start()
}
