//! Writes a text in double quotes where that needs no more escapes.

/// The body of a text without escapes for quotes, for a comparison.
fn unescaped(text: &[u8]) -> impl Iterator<Item = u8> + '_ {
    let body = text.get(1..text.len().max(2) - 1).unwrap_or_default();
    let mut at = 0;
    std::iter::from_fn(move || {
        let byte = *body.get(at)?;
        let next = body.get(at + 1).copied();
        at += 1;
        if byte != b'\\' {
            return Some((byte, None));
        }
        at += 1;
        match next {
            Some(quote @ (b'"' | b'\'')) => Some((quote, None)),
            other => Some((byte, other)),
        }
    })
    .flat_map(|(first, second)| [Some(first), second].into_iter().flatten())
}

pub(super) fn is_same(first: &[u8], second: &[u8]) -> bool {
    unescaped(first).eq(unescaped(second))
}

/// Whether the text holds no more double quotes than single ones.
fn prefers_double(text: &[u8]) -> bool {
    let count = |quote: u8| unescaped(text).filter(|&byte| byte == quote).count();
    let doubles = count(b'"');
    doubles == 0 || doubles <= count(b'\'')
}

/// Whether the text is already written the way `write` would.
pub(super) fn is_settled(text: &[u8]) -> bool {
    text[0] == b'"' && !text.contains(&b'\\')
}

pub(super) fn write(text: &[u8], out: &mut Vec<u8>) {
    let quote = if prefers_double(text) { b'"' } else { b'\'' };
    let body = &text[1..text.len() - 1];
    out.push(quote);
    let mut at = 0;
    while let Some(&byte) = body.get(at) {
        at += 1;
        let (byte, is_escaped) = match (byte, body.get(at)) {
            (b'\\', Some(&next)) => {
                at += 1;
                (next, true)
            }
            _ => (byte, false),
        };
        let keeps_escape = if matches!(byte, b'"' | b'\'') {
            byte == quote
        } else {
            is_escaped
        };
        if keeps_escape {
            out.push(b'\\');
        }
        out.push(byte);
    }
    out.push(quote);
}

#[cfg(test)]
mod tests {
    use super::{is_same, write};

    #[track_caller]
    fn writes(text: &str, expected: &str) {
        let mut out = Vec::new();
        write(text.as_bytes(), &mut out);
        assert_eq!(String::from_utf8_lossy(&out), expected);
        assert!(is_same(text.as_bytes(), &out));
    }

    #[test]
    fn double_quotes_win_unless_they_need_more_escapes() {
        writes("'a'", "\"a\"");
        writes(r"'it\'s'", r#""it's""#);
        writes(r#"'a "b" c'"#, r#"'a "b" c'"#);
        writes(r#""a \"b\" c""#, r#"'a "b" c'"#);
        writes(r#"'\'a\' "b'"#, r#""'a' \"b""#);
    }

    #[test]
    fn other_escapes_stay() {
        writes(r"'\\\n\65\u{1F600}\z'", r#""\\\n\65\u{1F600}\z""#);
        writes("'a\\\nb'", "\"a\\\nb\"");
    }

    #[test]
    fn texts_with_other_contents_differ() {
        assert!(!is_same(b"'a'", b"\"b\""));
        assert!(!is_same(br"'\n'", b"\"n\""));
    }
}
