use xfmt_syntax::{Kind, Span};

use crate::{Finding, Rule, shell::Shell};

/// Checks the commands under `scripts` in a `package.json`.
pub(crate) fn check(source: &[u8], spans: &[Span], shell: &mut Shell, findings: &mut Vec<Finding>) {
    let mut depth = 0usize;
    let mut end = 0;
    let mut in_scripts = false;
    let mut strings = spans
        .iter()
        .filter(|span| span.kind == Kind::String)
        .peekable();
    while let Some(span) = strings.next() {
        let gap = &source[end..span.start];
        for byte in gap {
            match byte {
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        end = span.end;
        let is_value = gap.trim_ascii() == b":";
        if in_scripts && depth < 2 {
            return;
        }
        if in_scripts && is_value {
            check_command(source, span, shell, findings);
        }
        let next = strings.peek().map_or(source.len(), |next| next.start);
        in_scripts |= depth == 1
            && !is_value
            && &source[span.start..span.end] == b"\"scripts\""
            && source[end..next].contains(&b'{');
    }
}

fn check_command(source: &[u8], span: &Span, shell: &mut Shell, findings: &mut Vec<Finding>) {
    let text = &source[span.start + 1..span.end.max(span.start + 2) - 1];
    if text.contains(&b'\\') || shell.split(text).is_none() {
        return;
    }
    let ignored = shell.failures(text, false).ignored;
    findings.extend(ignored.iter().map(|found| {
        Finding::new(
            Rule::IgnoredFailure,
            span.start + 1 + found.offset,
            found.message,
        )
    }));
}
