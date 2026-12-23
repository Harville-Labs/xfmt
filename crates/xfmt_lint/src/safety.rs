use std::ops::Range;

use memchr::memmem;
use xfmt_syntax::{Kind, Span, Syntax};

use crate::{Finding, Rule};

const MARKER: &str = "SAFETY:";
const LONGEST_START: usize = 1000;

/// Drops the findings about `// SAFETY:` comments that stand directly above `unsafe` Rust code.
pub fn allow_safety_comments(
    syntax: &Syntax,
    source: &[u8],
    spans: &[Span],
    findings: &mut Vec<Finding>,
) {
    if syntax.name != "Rust" || !findings.iter().any(|finding| finding.rule == Rule::Comment) {
        return;
    }
    let mut allowed: Vec<Range<usize>> = Vec::new();
    let mut index = 0;
    while let Some(first) = spans.get(index) {
        index += 1;
        if first.kind == Kind::String || !is_safety(&source[first.start..first.end]) {
            continue;
        }
        let mut end = first.end;
        while let Some(next) = spans.get(index)
            && next.kind != Kind::String
            && continues(&source[end..next.start])
        {
            end = next.end;
            index += 1;
        }
        if explains_unsafe(&source[end..]) {
            allowed.push(first.start..end);
        }
    }
    findings.retain(|finding| {
        let after = allowed.partition_point(|range| range.start <= finding.offset);
        let is_allowed = after > 0 && finding.offset < allowed[after - 1].end;
        finding.rule != Rule::Comment || !is_allowed
    });
}

fn is_safety(comment: &[u8]) -> bool {
    let body = comment.trim_ascii_start();
    let opener = body
        .iter()
        .take_while(|byte| matches!(byte, b'/' | b'*'))
        .count();
    body[opener..]
        .trim_ascii_start()
        .starts_with(MARKER.as_bytes())
}

/// Whether only one line break lies between two comments.
fn continues(gap: &[u8]) -> bool {
    gap.iter().all(u8::is_ascii_whitespace) && memchr::memchr_iter(b'\n', gap).count() <= 1
}

/// Whether the statement right below a comment has an `unsafe` before its first `;` or `}`.
fn explains_unsafe(after: &[u8]) -> bool {
    let after = &after[..after.len().min(LONGEST_START)];
    let code = after.trim_ascii_start();
    let gap = &after[..after.len() - code.len()];
    let end = memchr::memchr2(b';', b'}', code).unwrap_or(code.len());
    let code = &code[..end];
    let is_word = |at: usize| {
        let before = at.checked_sub(1).map(|index| code[index]);
        let next = code.get(at + "unsafe".len());
        !before.is_some_and(is_word_byte) && !next.copied().is_some_and(is_word_byte)
    };
    continues(gap) && memmem::find_iter(code, b"unsafe").any(is_word)
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}
