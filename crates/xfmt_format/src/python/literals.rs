use super::lex::{CLASS, DIGIT, WORD};

/// Returns where a number ends if it is already written the usual way.
pub(super) fn number_end(source: &[u8], start: usize) -> Option<usize> {
    let byte = |at: usize| source.get(at).copied().unwrap_or(b'\n');
    let digits = |mut at: usize| {
        while byte(at).is_ascii_digit() || byte(at) == b'_' {
            at += 1;
        }
        at
    };
    let mut at = digits(start);
    if byte(at) == b'.' {
        if !byte(at + 1).is_ascii_digit() {
            return None;
        }
        at = digits(at + 1);
    }
    if byte(at) == b'e' {
        at = digits(at + 1 + usize::from(byte(at + 1) == b'-'));
    } else if matches!(byte(at), b'o' | b'b') && at == start + 1 {
        at = digits(at + 1);
    } else if byte(at) == b'x' && at == start + 1 {
        at += 1;
        while matches!(byte(at), b'0'..=b'9' | b'A'..=b'F' | b'_') {
            at += 1;
        }
    }
    at += usize::from(byte(at) == b'j');
    let ends = !matches!(CLASS[usize::from(byte(at))], WORD | DIGIT) && byte(at) != b'.';
    ends.then_some(at)
}

/// Returns where a string on one line ends if its prefix and escapes need no change and double quotes suit it.
pub(super) fn string_end(source: &[u8], start: usize, quote: usize) -> Option<usize> {
    let (is_raw, has_fields) = match source[start..quote] {
        [] | [b'b'] => (false, false),
        [b'r'] | [b'r', b'b'] => (true, false),
        [b'f'] => (false, true),
        [b'r', b'f'] => (true, true),
        _ => return None,
    };
    let mark = source[quote];
    let mut at = quote + 1;
    loop {
        match *source.get(at)? {
            byte if byte == mark => break,
            b'"' if mark == b'\'' => return None,
            b'\n' => return None,
            b'\\' => {
                let next = *source.get(at + 1)?;
                let kept = is_raw && !matches!(next, b'"' | b'\'' | b'\\')
                    || matches!(next, b'n' | b't' | b'r' | b'\\' | b'0');
                if !kept {
                    return None;
                }
                at += 2;
            }
            b'{' if has_fields => at = field_end(source, at + 1)?,
            _ => at += 1,
        }
    }
    let is_triple = at == quote + 1 && source.get(at + 1) == Some(&mark);
    (!is_triple).then_some(at + 1)
}

/// Returns where a replacement field ends if it only names a value.
fn field_end(source: &[u8], start: usize) -> Option<usize> {
    let rest = &source[start..];
    if rest.first() == Some(&b'{') {
        return Some(start + 1);
    }
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut previous = b'{';
    for (length, &byte) in rest.iter().enumerate() {
        let fits = match byte {
            b'}' => return (is_word(previous) || previous == b')').then_some(start + length + 1),
            b'.' => is_word(previous) && !previous.is_ascii_digit() || previous == b')',
            b'(' => is_word(previous),
            b')' => is_word(previous) || previous == b'(',
            b'0'..=b'9' => is_word(previous),
            b':' if is_word(previous) || previous == b')' => {
                let spec = &rest[length..];
                let end = spec.iter().position(|byte| {
                    !matches!(byte, b' '..=b'~')
                        || matches!(byte, b'{' | b'}' | b'"' | b'\'' | b'\\')
                })?;
                return (spec[end] == b'}').then_some(start + length + end + 1);
            }
            _ => is_word(byte) && previous != b')',
        };
        if !fits {
            return None;
        }
        previous = byte;
    }
    None
}
