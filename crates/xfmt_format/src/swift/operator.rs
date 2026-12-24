use super::token::Kind;

fn starts_operator(character: char) -> bool {
    matches!(
        character,
        '/' | '=' | '-' | '+' | '*' | '%' | '<' | '>' | '!' | '&' | '|' | '^' | '~' | '.' | '?'
    ) || matches!(
        character as u32,
        0xa1..=0xa7
        | 0xa9
        | 0xab
        | 0xac
        | 0xae
        | 0xb0
        | 0xb1
        | 0xb6
        | 0xbb
        | 0xbf
        | 0xd7
        | 0xf7
        | 0x2016..=0x2017
        | 0x2020..=0x2027
        | 0x2030..=0x203e
        | 0x2041..=0x2053
        | 0x2055..=0x205e
        | 0x2190..=0x23ff
        | 0x2500..=0x2775
        | 0x2794..=0x2bff
        | 0x2e00..=0x2e7f
        | 0x3001..=0x3003
        | 0x3008..=0x3020
        | 0x3030
    )
}

fn continues_operator(character: char) -> bool {
    starts_operator(character)
        || matches!(
            character as u32,
            0x300..=0x36f
            | 0x1dc0..=0x1dff
            | 0x20d0..=0x20ff
            | 0xfe00..=0xfe0f
            | 0xfe20..=0xfe2f
            | 0xe0100..=0xe01ef
        )
}

pub(super) fn starts_identifier(source: &str, at: usize) -> bool {
    source[at..].chars().next().is_some_and(|character| {
        character.is_ascii_alphabetic()
            || character == '_'
            || (!character.is_ascii()
                && !character.is_whitespace()
                && !continues_operator(character))
    })
}

pub(super) fn identifier_end(source: &str, start: usize) -> usize {
    let bytes = source.as_bytes();
    let mut at = start;
    loop {
        while bytes
            .get(at)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
        {
            at += 1;
        }
        match source[at..].chars().next() {
            Some(character)
                if !character.is_ascii()
                    && !character.is_whitespace()
                    && !starts_operator(character) =>
            {
                at += character.len_utf8();
            }
            _ => return at,
        }
    }
}

/// Finds the end of the operator at `start`, or returns `start` if there is none.
pub(super) fn operator_end(source: &str, start: usize) -> usize {
    let bytes = source.as_bytes();
    let mut end = start;
    for (offset, character) in source[start..].char_indices() {
        let is_part = if offset == 0 {
            starts_operator(character)
        } else {
            continues_operator(character) && (character != '.' || bytes[start] == b'.')
        };
        let at = start + offset;
        let starts_comment = character == '/' && matches!(bytes.get(at + 1), Some(b'/' | b'*'));
        let starts_placeholder = character == '<' && bytes.get(at + 1) == Some(&b'#');
        if !is_part || (offset > 0 && (starts_comment || starts_placeholder)) {
            break;
        }
        end = at + character.len_utf8();
    }
    end
}

pub(super) fn is_left_bound(bytes: &[u8], at: usize) -> bool {
    let Some(previous) = at.checked_sub(1).map(|index| bytes[index]) else {
        return false;
    };
    match previous {
        b' ' | b'\n' | b'\t' | b'(' | b'[' | b'{' | b',' | b';' | b':' | 0 => false,
        b'/' => at < 2 || bytes[at - 2] != b'*',
        0xa0 => at < 2 || bytes[at - 2] != 0xc2,
        _ => true,
    }
}

fn is_right_bound(bytes: &[u8], end: usize, is_left_bound: bool) -> bool {
    match bytes.get(end) {
        None | Some(b' ' | b'\n' | b'\t' | b')' | b']' | b'}' | b',' | b';' | b':' | 0) => false,
        Some(b'.') => !is_left_bound,
        Some(b'/') => !matches!(bytes.get(end + 1), Some(b'/' | b'*')),
        Some(0xc2) => bytes.get(end + 1) != Some(&0xa0),
        Some(_) => true,
    }
}

/// Says what an operator is from the blanks around it, or nothing for the end of a comment.
pub(super) fn classify(bytes: &[u8], start: usize, end: usize) -> Option<Kind> {
    let left = is_left_bound(bytes, start);
    let right = is_right_bound(bytes, end, left);
    let text = &bytes[start..end];
    Some(match text {
        b"=" => Kind::Equal,
        b"&" if right && !left => Kind::PrefixAmpersand,
        b"." => Kind::Period,
        b"?" if left => Kind::PostfixQuestion,
        b"?" => Kind::InfixQuestion,
        b"->" => Kind::Arrow,
        _ if memchr::memmem::find(text, b"*/").is_some() => return None,
        _ if left == right => Kind::BinaryOperator,
        _ if left => Kind::PostfixOperator,
        _ => Kind::PrefixOperator,
    })
}
