use memchr::memchr;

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
    let mut at = 0;
    source
        .split_inclusive(|&byte| byte == b'\n')
        .map(move |line| {
            let start = at;
            at += line.len();
            (start, line)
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
        let quote = |byte: &u8| matches!(byte, b'"' | b'\'');
        let start = usize::from(self.value.first().is_some_and(quote));
        let end = self.value.len() - usize::from(self.value.last().is_some_and(quote));
        self.value.get(start..end).unwrap_or_default()
    }
}

fn without_comment(value: &[u8]) -> &[u8] {
    let comment = memchr::memmem::find(value, b" #").unwrap_or(value.len());
    value[..comment].trim_ascii_end()
}
