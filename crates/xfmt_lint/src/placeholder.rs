//! Reads the placeholders in the text of a format string.

const FLAGS: &[u8] = b"-+ #0";
const CONVERSIONS: &[u8] = b"diouxXeEfFgGcrsab";

/// How many values `%` puts into a text. There is no answer when it takes them by name.
pub(crate) fn percents(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut count = 0;
    let mut at = 0;
    while let Some(found) = memchr::memchr(b'%', bytes.get(at..)?) {
        at += found + 1;
        if bytes.get(at) == Some(&b'%') {
            at += 1;
            continue;
        }
        let is_detail = |byte: &u8| byte.is_ascii_digit() || *byte == b'.' || FLAGS.contains(byte);
        while bytes.get(at).is_some_and(is_detail) {
            at += 1;
        }
        if !CONVERSIONS.contains(bytes.get(at)?) {
            return None;
        }
        count += 1;
        at += 1;
    }
    Some(count)
}

/// What `str.format` puts into a text.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Braces<'a> {
    /// The positions that are used, each once and in order.
    pub(crate) positions: Vec<usize>,
    pub(crate) names: Vec<&'a str>,
}

/// Reads the fields of `str.format`. There is no answer for a text that it would reject.
pub(crate) fn braces(text: &str) -> Option<Braces<'_>> {
    let bytes = text.as_bytes();
    let mut found = Braces::default();
    let mut automatic = 0;
    let mut has_numbers = false;
    let mut depth = 0usize;
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let is_double = bytes.get(at + 1) == Some(&byte);
        at += 1;
        match byte {
            b'{' | b'}' if depth == 0 && is_double => at += 1,
            b'}' => depth = depth.checked_sub(1)?,
            b'{' => {
                depth += 1;
                let rest = &text[at..];
                let name = &rest[..rest.find(|byte: char| "{}:!.[".contains(byte))?];
                at += name.len();
                if name.is_empty() {
                    found.positions.push(automatic);
                    automatic += 1;
                } else if name.bytes().all(|byte| byte.is_ascii_digit()) {
                    has_numbers = true;
                    found.positions.push(name.parse().ok()?);
                } else {
                    found.names.push(name);
                }
            }
            _ => {}
        }
    }
    found.positions.sort_unstable();
    found.positions.dedup();
    let is_mixed = has_numbers && automatic > 0;
    (depth == 0 && !is_mixed).then_some(found)
}

/// The names in braces that open with `opening`, when every such brace holds a name with members.
pub(crate) fn names<'a>(text: &'a str, opening: &str) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find(opening) {
        let is_escaped = rest[..open].ends_with(['{', '\\']);
        rest = &rest[open + opening.len()..];
        let Some(close) = rest.find('}') else {
            return Vec::new();
        };
        let inner = &rest[..close];
        let is_mapping = inner.contains(": ");
        let path = &inner[..inner.find(['!', ':']).unwrap_or(close)];
        let is_name = path.split('.').all(|part| {
            part.starts_with(|first: char| first.is_alphabetic() || first == '_')
                && part
                    .chars()
                    .all(|rest| rest.is_alphanumeric() || rest == '_')
        });
        if !is_name || is_mapping || is_escaped || rest[close + 1..].starts_with('}') {
            return Vec::new();
        }
        found.push(path.split('.').next().unwrap_or(path));
        rest = &rest[close + 1..];
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{Braces, braces, names, percents};

    #[test]
    fn percents_count_values_and_skip_named_ones() {
        assert_eq!(percents("a %s %-5.2f%% %r"), Some(3));
        assert_eq!(percents("100%% sure"), Some(0));
        for unread in ["%(name)s", "%*d", "50% yes", "100%"] {
            assert_eq!(percents(unread), None, "{unread}");
        }
    }

    #[test]
    fn braces_list_positions_and_names() {
        let read = |positions: &[usize], names: &[&'static str]| {
            Some(Braces {
                positions: positions.to_vec(),
                names: names.to_vec(),
            })
        };
        assert_eq!(braces("{} {{x}} {:>{}}"), read(&[0, 1, 2], &[]));
        assert_eq!(braces("{1} {1} {a.b!r}"), read(&[1], &["a"]));
        for unread in ["{", "}", "{} {0}"] {
            assert_eq!(braces(unread), None, "{unread}");
        }
    }

    #[test]
    fn names_need_every_brace_to_hold_one() {
        assert_eq!(names("a {b} {c.d!r:>3}", "{"), ["b", "c"]);
        assert_eq!(names("a ${b}", "${"), ["b"]);
        for text in ["{{a}}", "{a} {1}", "{a", "{a b}", "{a: b}", "none"] {
            assert_eq!(names(text, "{"), [""; 0], "{text}");
        }
    }
}
