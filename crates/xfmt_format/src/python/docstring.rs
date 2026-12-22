use memchr::{memchr, memchr_iter, memrchr};
use xfmt_layout::write_spaces;

const TAB: usize = 8;

/// Writes a docstring at an indent: tidy quotes, no trailing spaces, and every line moved by
/// the same amount.
pub(crate) fn write(text: &[u8], indent: usize, out: &mut Vec<u8>) {
    let Some(open) = text.iter().position(|byte| matches!(byte, b'"' | b'\'')) else {
        return out.extend_from_slice(text);
    };
    let quote = text[open];
    let is_triple = text.len() >= open + 6 && text[open + 1] == quote && text[open + 2] == quote;
    let marks = if is_triple { 3 } else { 1 };
    if has_escaped_newline(text) {
        return out.extend_from_slice(text);
    }
    let quotes = &text[open..open + marks];
    let body = &text[open + marks..text.len() - marks];
    out.extend_from_slice(&text[..open + marks]);
    let first_end = memchr(b'\n', body).unwrap_or(body.len());
    let first = trim_start(trim_end(&body[..first_end]));
    if first.first() == Some(&quote) {
        out.push(b' ');
    }
    let start = out.len();
    out.extend_from_slice(first);
    let rest = body.get(first_end + 1..);
    let is_blank = rest.is_none_or(|rest| trim_end(rest).is_empty());
    if is_blank && first.is_empty() {
        if !body.is_empty() {
            out.push(b' ');
        }
        return out.extend_from_slice(quotes);
    }
    if let Some(rest) = rest
        && !is_blank
    {
        let last_start = memrchr(b'\n', rest).map_or(0, |newline| newline + 1);
        write_lines(rest, indent, out);
        if trim_end(&rest[last_start..]).is_empty() {
            write_spaces(out, indent);
            return out.extend_from_slice(quotes);
        }
    }
    let written = &out[start..];
    if written.last() == Some(&quote) || ends_in_backslash(written) {
        out.push(b' ');
    }
    out.extend_from_slice(quotes);
}

/// Whether the bytes from `start` to `end` are a docstring that `write` would leave alone, and
/// end their line.
pub(crate) fn is_tidy(source: &[u8], start: usize, end: usize, indent: usize) -> bool {
    let text = &source[start..end];
    let (is_raw, quoted) = match text.strip_prefix(b"r") {
        Some(quoted) => (true, quoted),
        None => (false, text),
    };
    let body = quoted
        .strip_prefix(b"\"\"\"")
        .and_then(|rest| rest.strip_suffix(b"\"\"\""));
    let Some(body) = body else { return false };
    let (Some(&first), Some(&last)) = (body.first(), body.last()) else {
        return false;
    };
    let has_backslash = memchr(b'\\', body).is_some();
    let is_kept = if is_raw {
        !has_escaped_newline(body)
    } else {
        !has_backslash
    };
    if !is_kept
        || source.get(end) != Some(&b'\n')
        || is_space(first) && first != b'\n'
        || first == b'"'
    {
        return false;
    }
    let mut lines = memchr_iter(b'\n', body).peekable();
    if lines.peek().is_none() {
        return !is_space(last) && !matches!(last, b'"' | b'\\');
    }
    let mut touches_margin = false;
    while let Some(newline) = lines.next() {
        let line_end = lines.peek().copied().unwrap_or(body.len());
        let line = &body[newline + 1..line_end];
        let is_last = line_end == body.len();
        let before = body[..newline].last().copied().unwrap_or(b'\n');
        if is_space(before) && before != b'\n' {
            return false;
        }
        if line.is_empty() && !is_last {
            continue;
        }
        let blanks = line.iter().take_while(|&&byte| byte == b' ').count();
        if is_last && blanks == line.len() {
            let has_text = before != b'\n';
            return blanks == indent && has_text && touches_margin;
        }
        if blanks < indent || blanks == line.len() || is_space(line[blanks]) {
            return false;
        }
        touches_margin |= blanks == indent;
    }
    touches_margin && !is_space(last) && !matches!(last, b'"' | b'\\')
}

/// Whether the bytes from `start` to `end` are a string that stands alone on its lines and
/// needs no change.
pub(crate) fn is_tidy_statement(source: &[u8], start: usize, end: usize) -> bool {
    let text = &source[start..end];
    let is_whole = text.len() >= 6 && text.starts_with(b"\"\"\"") && text.ends_with(b"\"\"\"");
    is_whole && source.get(end) == Some(&b'\n') && memchr(b'\\', text).is_none()
}

/// Whether a backslash ends a line, which makes the line breaks part of the text's layout.
fn has_escaped_newline(text: &[u8]) -> bool {
    memchr_iter(b'\\', text).any(|at| {
        let rest = text[at + 1..].iter();
        let next = rest.copied().find(|&byte| byte == b'\n' || !is_space(byte));
        next == Some(b'\n')
    })
}

fn write_lines(rest: &[u8], indent: usize, out: &mut Vec<u8>) {
    let common = rest
        .split(|&byte| byte == b'\n')
        .filter(|line| !trim_end(line).is_empty())
        .map(|line| indentation(line).0)
        .min()
        .unwrap_or(0);
    for line in rest.split(|&byte| byte == b'\n') {
        out.push(b'\n');
        let (width, length) = indentation(line);
        let content = trim_end(&line[length.min(line.len())..]);
        if !content.is_empty() {
            write_spaces(out, indent + width - common);
            out.extend_from_slice(content);
        }
    }
}

/// Returns the columns and bytes of whitespace a line starts with.
fn indentation(line: &[u8]) -> (usize, usize) {
    let mut width = 0;
    for (length, byte) in line.iter().enumerate() {
        match byte {
            b' ' => width += 1,
            b'\t' => width = (width / TAB + 1) * TAB,
            _ => return (width, length),
        }
    }
    (width, line.len())
}

fn ends_in_backslash(line: &[u8]) -> bool {
    line.iter().rev().take_while(|&&byte| byte == b'\\').count() % 2 == 1
}

fn trim_start(text: &[u8]) -> &[u8] {
    let start = text.iter().position(|&byte| !is_space(byte));
    &text[start.unwrap_or(text.len())..]
}

fn trim_end(text: &[u8]) -> &[u8] {
    let end = text.iter().rposition(|&byte| !is_space(byte));
    &text[..end.map_or(0, |last| last + 1)]
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | 0x0C | 0x0B)
}
