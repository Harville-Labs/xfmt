use super::token::{Kind, Token};

fn is_after_operand(previous: Option<Token>, source: &str) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    match previous.kind {
        Kind::LeftBrace
        | Kind::LeftParen
        | Kind::LeftSquare
        | Kind::PrefixOperator
        | Kind::PrefixAmpersand
        | Kind::BinaryOperator
        | Kind::Equal
        | Kind::Semicolon
        | Kind::Comma
        | Kind::Colon
        | Kind::InfixQuestion
        | Kind::PoundIf
        | Kind::PoundElse
        | Kind::PoundElseif
        | Kind::PoundEndif => false,
        Kind::Keyword => matches!(
            previous.text(source),
            "true" | "false" | "Any" | "nil" | "self" | "Self" | "super"
        ),
        _ => true,
    }
}

/// Finds the end of the regex literal that the `/` of an operator starts, if it starts one.
pub(super) fn operator_as_regex(
    bytes: &[u8],
    operator: usize,
    slash: usize,
    previous: Option<Token>,
    source: &str,
) -> Option<usize> {
    if is_after_operand(previous, source) {
        return None;
    }
    let after_prefix = slash > operator;
    if after_prefix && super::operator::is_left_bound(bytes, operator) {
        return None;
    }
    if matches!(
        bytes.get(slash + 1),
        None | Some(b' ' | b'\t' | b'\n' | b'*' | b'/')
    ) {
        return None;
    }
    let mut groups = 0_usize;
    let mut classes = 0_usize;
    let mut at = slash + 1;
    loop {
        match *bytes.get(at)? {
            b'\n' => return None,
            b'\\' => at += 1,
            b'/' => {
                let is_spaced = matches!(bytes[at - 1], b' ' | b'\t') && bytes[at - 2] != b'\\';
                let starts_comment = matches!(bytes.get(at + 1), Some(b'*' | b'/'));
                return (!is_spaced && !starts_comment).then_some(at + 1);
            }
            b'(' if classes == 0 => groups += 1,
            b')' if classes == 0 => groups = groups.checked_sub(1)?,
            b'[' => classes += 1,
            b']' => classes = classes.saturating_sub(1),
            _ => {}
        }
        at += 1;
    }
}

/// Finds the end of `#/a regex/#`, which can span lines.
pub(super) fn extended(bytes: &[u8], start: usize, pounds: usize) -> Option<usize> {
    let open = start + pounds;
    let line = super::trivia::line_end(bytes, open + 1);
    let is_multiline = bytes[open + 1..line]
        .iter()
        .all(|byte| matches!(byte, b' ' | b'\t'));
    let mut at = open + 1;
    loop {
        match *bytes.get(at)? {
            b'\n' if !is_multiline => return None,
            b'\\' => at += 1,
            b'/' if bytes
                .get(at + 1..at + 1 + pounds)
                .is_some_and(|run| run.iter().all(|byte| *byte == b'#')) =>
            {
                return Some(at + 1 + pounds);
            }
            _ => {}
        }
        at += 1;
    }
}
