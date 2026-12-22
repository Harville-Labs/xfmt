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
