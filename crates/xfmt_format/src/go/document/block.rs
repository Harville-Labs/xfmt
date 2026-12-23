use std::borrow::Cow;

fn is_blank(text: &str) -> bool {
    text.bytes().all(|byte| byte <= b' ')
}

fn common_prefix<'a>(left: &'a str, right: &str) -> &'a str {
    let pairs = left.bytes().zip(right.bytes());
    let length = pairs
        .take_while(|(left, right)| left == right && (*left <= b' ' || *left == b'*'))
        .count();
    &left[..length]
}

/// Splits a `/* */` comment into lines without the indentation they share. A comment that is
/// about to be indented for the first time gets the indentation it would have had after that.
pub(in crate::go) fn block_lines(text: &str, is_indented: bool) -> Vec<Cow<'_, str>> {
    let mut lines: Vec<Cow<str>> = text.split('\n').map(Cow::Borrowed).collect();
    if is_indented {
        for line in &mut lines[1..] {
            *line = Cow::Owned(format!("   {line}"));
        }
    }
    if lines.len() > 1 {
        remove_prefix(&mut lines);
    }
    lines
}

fn remove_prefix(lines: &mut [Cow<str>]) {
    let count = lines.len();
    let mut prefix: Option<String> = None;
    for line in &mut lines[1..count - 1] {
        if is_blank(line) {
            *line = Cow::Borrowed("");
        } else {
            let shared = prefix.as_deref().unwrap_or(line);
            prefix = Some(common_prefix(shared, line).to_owned());
        }
    }
    let last = lines[count - 1].clone();
    let mut prefix = prefix.unwrap_or_else(|| common_prefix(&last, &last).to_owned());
    let has_stars = prefix.contains('*');
    if let Some(at) = prefix.find('*') {
        prefix.truncate(at);
        if prefix.ends_with(' ') {
            prefix.pop();
        }
    } else {
        shorten(&mut prefix, &lines[0][2..]);
    }
    let before = last.split("*/").next().unwrap_or_default();
    if is_blank(before) {
        let close = if has_stars { " */" } else { "*/" };
        lines[count - 1] = Cow::Owned(prefix.clone() + close);
    } else {
        prefix.truncate(common_prefix(&prefix, &last).len());
    }
    for line in &mut lines[1..] {
        if !line.is_empty() {
            *line = Cow::Owned(line[prefix.len()..].to_owned());
        }
    }
}

/// Leaves out of `prefix` what lines up the text with that on the first line, `first`.
fn shorten(prefix: &mut String, first: &str) {
    if is_blank(first) {
        let kept = prefix
            .trim_end_matches(' ')
            .len()
            .max(prefix.len().saturating_sub(3));
        if kept == prefix.len() && prefix.ends_with('\t') {
            prefix.pop();
        } else {
            prefix.truncate(kept);
        }
        return;
    }
    let length = first.bytes().take_while(|byte| *byte <= b' ').count();
    let blank = &first[..length];
    let suffix = if blank.starts_with('\t') {
        blank.to_owned()
    } else {
        format!("  {blank}")
    };
    if prefix.ends_with(&suffix) {
        prefix.truncate(prefix.len() - suffix.len());
    }
}
