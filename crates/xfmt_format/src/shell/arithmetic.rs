use memchr::memchr;

const OPERATORS: &[&[u8]] = &[
    b"<<=", b">>=", b"**", b"++", b"--", b"<<", b">>", b"<=", b">=", b"==", b"!=", b"&&", b"||",
    b"+=", b"-=", b"*=", b"/=", b"%=", b"&=", b"^=", b"|=", b"+", b"-", b"*", b"/", b"%", b"<",
    b">", b"&", b"^", b"|", b"=", b"!", b"~", b"?", b":", b",", b"(", b")", b";",
];

/// Writes `((...))` or `$((...))` with one space around each operator, or returns `None` if it
/// can't tell what every character is for.
pub(super) fn space_out(text: &[u8]) -> Option<Vec<u8>> {
    let start = if text.starts_with(b"$") { 3 } else { 2 };
    let inner = text.get(start..text.len().checked_sub(2)?)?;
    let is_unclear = |byte: &u8| matches!(byte, b'\'' | b'`' | b'\\' | b'\n');
    if inner.iter().any(is_unclear) {
        return None;
    }
    let mut out = text[..start].to_vec();
    let mut depth = 0usize;
    let mut follows_value = false;
    let mut wants_space = false;
    let mut rest = inner.trim_ascii();
    while !rest.is_empty() {
        let (length, is_value) = match operator(rest) {
            Some(operator) => (operator.len(), false),
            None => (value(rest)?, true),
        };
        let (token, after) = rest.split_at(length);
        let next = after.trim_ascii_start();
        let is_step = matches!(token, b"++" | b"--");
        if is_value || token == b"(" {
            if follows_value {
                return None;
            }
            depth += usize::from(!is_value);
            space(&mut out, wants_space);
            follows_value = is_value;
            wants_space = false;
        } else if token == b")" {
            if !follows_value {
                return None;
            }
            depth = depth.checked_sub(1)?;
        } else if follows_value && is_step {
            if operator(next).is_none_or(|next| next == b"(") && !next.is_empty() {
                return None;
            }
        } else if follows_value {
            if !matches!(token, b"," | b";") {
                out.push(b' ');
            }
            if matches!(token, b"!" | b"~") {
                return None;
            }
            follows_value = false;
            wants_space = true;
        } else {
            let is_sign = is_step || matches!(token, b"+" | b"-");
            if !is_sign && !matches!(token, b"!" | b"~") {
                return None;
            }
            if is_sign && matches!(next.first(), Some(b'+' | b'-')) {
                return None;
            }
            space(&mut out, wants_space);
            wants_space = false;
        }
        out.extend_from_slice(token);
        rest = next;
    }
    if !follows_value || depth > 0 {
        return None;
    }
    out.extend_from_slice(b"))");
    Some(out)
}

/// Whether two texts differ only in spaces.
pub(super) fn is_same(before: &[u8], after: &[u8]) -> bool {
    let is_visible = |byte: &&u8| !matches!(byte, b' ' | b'\t');
    before
        .iter()
        .filter(is_visible)
        .eq(after.iter().filter(is_visible))
}

fn space(out: &mut Vec<u8>, is_wanted: bool) {
    if is_wanted {
        out.push(b' ');
    }
}

fn operator(text: &[u8]) -> Option<&'static [u8]> {
    OPERATORS
        .iter()
        .find(|operator| text.starts_with(operator))
        .copied()
}

/// Returns the length of the number, the name or the expansion that a text starts with.
fn value(text: &[u8]) -> Option<usize> {
    let mut length = 0;
    while let Some(&byte) = text.get(length) {
        length += match byte {
            b'_' | b'#' | b'@' | b'.' | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' => 1,
            b'"' => 2 + memchr(b'"', &text[length + 1..])?,
            b'[' if length > 0 => bracketed(&text[length..], b'[', b']')?,
            b'$' => match text.get(length + 1)? {
                b'{' => 1 + bracketed(&text[length + 1..], b'{', b'}')?,
                b'(' => 1 + bracketed(&text[length + 1..], b'(', b')')?,
                b'[' => return None,
                b'#' | b'?' | b'!' | b'$' | b'*' | b'@' | b'-' => 2,
                _ => 1,
            },
            _ => break,
        };
    }
    (length > 0).then_some(length)
}

fn bracketed(text: &[u8], open: u8, close: u8) -> Option<usize> {
    let mut depth = 0usize;
    for (index, &byte) in text.iter().enumerate() {
        depth += usize::from(byte == open);
        if byte == close {
            depth -= 1;
            if depth == 0 {
                return Some(index + 1);
            }
        }
    }
    None
}
