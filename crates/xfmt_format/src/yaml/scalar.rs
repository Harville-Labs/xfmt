use memchr::{memchr, memmem};
use xfmt_layout::write_spaces;

use super::{
    USUAL_INDENT,
    reader::{fail, line_end, skip_spaces},
    value::has_template,
};
use crate::Unformattable;

/// The first line of a `|` or `>` scalar.
#[derive(Debug, Clone, Copy)]
pub(super) struct Header<'a> {
    opener: u8,
    /// How far the text is indented from its parent, or 0 if the text shows it.
    pub(super) indentation: usize,
    /// `+`, `-` or nothing.
    pub(super) chomping: Option<u8>,
    pub(super) comment: Option<&'a [u8]>,
    /// Where the line break after it is.
    pub(super) end: usize,
}

pub(super) fn header(source: &[u8], start: usize) -> Result<Header<'_>, Unformattable> {
    let mut at = start + 1;
    let (mut chomping, mut indentation) = (None, 0);
    while let Some(&byte) = source.get(at) {
        match byte {
            b'+' | b'-' if chomping.is_none() => chomping = Some(byte),
            b'1'..=b'9' if indentation == 0 => indentation = usize::from(byte - b'0'),
            _ => break,
        }
        at += 1;
    }
    let text = skip_spaces(source, at);
    let end = line_end(source, at);
    let comment = match source.get(text) {
        Some(b'#') if text > at => Some(source[text..end].trim_ascii_end()),
        None | Some(b'\n') => None,
        _ => return fail(at, "something follows `|` or `>`"),
    };
    Ok(Header {
        opener: source[start],
        indentation,
        chomping,
        comment,
        end,
    })
}

/// Finds where a `|` or `>` scalar ends, and the column its text starts at.
pub(super) fn block_end(
    source: &[u8],
    start: usize,
    parent: Option<usize>,
) -> Result<(usize, usize), Unformattable> {
    let header = header(source, start)?;
    let Some(parent) = parent else {
        return fail(start, "a whole document is a `|` or `>` scalar");
    };
    let mut column = (header.indentation > 0).then_some(parent + header.indentation);
    let mut end = header.end;
    let mut last_blank = header.end;
    let mut widest_blank = 0;
    while last_blank + 1 < source.len() {
        let line = last_blank + 1;
        let next = line_end(source, line);
        let text = &source[line..next];
        let spaces = text.iter().take_while(|&&byte| byte == b' ').count();
        if spaces == text.len() && column.is_none_or(|column| spaces <= column) {
            widest_blank = widest_blank.max(spaces);
            last_blank = next;
            continue;
        }
        if column.is_none() && spaces > parent {
            if widest_blank > spaces {
                return fail(
                    line,
                    "a `|` or `>` scalar starts with a line of too many spaces",
                );
            }
            column = Some(spaces);
        }
        if column.is_none_or(|column| spaces < column) {
            if text.get(spaces) == Some(&b'\t') {
                return fail(line, "a tab is used as indentation");
            }
            break;
        }
        end = next;
        last_blank = next;
    }
    if header.chomping == Some(b'+') {
        end = last_blank.min(source.len());
    }
    Ok((end, column.unwrap_or(parent + USUAL_INDENT)))
}

/// Writes a `|` or `>` scalar with its text at another column.
pub(super) fn write_block(
    text: &[u8],
    column: usize,
    (indent, indent_width): (usize, usize),
    comment_gap: usize,
    out: &mut Vec<u8>,
) -> Result<(), Unformattable> {
    let header = header(text, 0)?;
    out.push(header.opener);
    if header.indentation > 0 {
        out.push(b'0' + indent_width as u8);
    }
    out.extend(header.chomping);
    if let Some(comment) = header.comment {
        write_spaces(out, comment_gap);
        out.extend_from_slice(comment);
    }
    let mut at = header.end;
    while at < text.len() {
        let end = line_end(text, at + 1);
        out.push(b'\n');
        if let Some(line @ [_, ..]) = text[at + 1..end].get(column..) {
            write_spaces(out, indent);
            out.extend_from_slice(line);
        }
        at = end;
    }
    Ok(())
}

/// Writes a plain or quoted scalar, with the lines after its first at `indent`.
pub(super) fn write_scalar(text: &[u8], indent: usize, out: &mut Vec<u8>) {
    let start = out.len();
    let mut lines = text;
    while let Some(end) = memchr(b'\n', lines) {
        out.extend_from_slice(trim_end(&lines[..end]));
        out.push(b'\n');
        lines = &lines[skip_spaces(lines, end + 1)..];
        if lines.first() != Some(&b'\n') {
            write_spaces(out, indent);
        }
    }
    out.extend_from_slice(lines);
    if matches!(text[0], b'"' | b'\'') {
        choose_quotes(start, out);
    }
}

/// Writes a quoted scalar with its lines joined by spaces, which is how YAML reads them.
pub(super) fn write_joined(text: &[u8], out: &mut Vec<u8>) {
    let start = out.len();
    for (index, line) in text.split(|&byte| byte == b'\n').enumerate() {
        if index > 0 {
            out.push(b' ');
        }
        let line = &line[if index > 0 { skip_spaces(line, 0) } else { 0 }..];
        out.extend_from_slice(if text.ends_with(line) {
            line
        } else {
            trim_end(line)
        });
    }
    choose_quotes(start, out);
}

/// Removes the spaces that end a line, but not one that a backslash protects.
pub(super) fn trim_end(line: &[u8]) -> &[u8] {
    let kept = line.trim_ascii_end();
    let slashes = kept.iter().rev().take_while(|&&byte| byte == b'\\');
    if slashes.count() % 2 == 1 && kept.len() < line.len() {
        &line[..=kept.len()]
    } else {
        kept
    }
}

/// Uses double quotes, unless the text has more need of single ones.
///
/// Text with `{{` or `${` keeps its quotes, because a tool may fill it in before it is read as
/// YAML, and what it adds can mean something else inside other quotes.
fn choose_quotes(start: usize, out: &mut Vec<u8>) {
    let quote = out[start];
    let raw = &out[start + 1..out.len() - 1];
    let has_slash = memchr(b'\\', raw).is_some();
    let has_double = memchr(b'"', raw).is_some();
    let new = match quote {
        b'"' if has_double && !has_escape_besides_quote(raw) => b'\'',
        b'\'' if !has_double && !has_slash => b'"',
        _ => return,
    };
    let is_filled_in = memmem::find_iter(raw, b"${").any(|at| raw.get(at + 2) != Some(&b'{'));
    if is_filled_in || has_template(raw) {
        return;
    }
    let raw = raw.to_vec();
    out.truncate(start);
    out.push(new);
    let mut bytes = raw.iter().peekable();
    while let Some(&byte) = bytes.next() {
        match byte {
            b'\\' if quote == b'"' => {}
            b'\'' if quote == b'\'' => {
                bytes.next();
                out.push(byte);
            }
            b'\'' => out.extend_from_slice(b"''"),
            _ => out.push(byte),
        }
    }
    out.push(new);
}

fn has_escape_besides_quote(raw: &[u8]) -> bool {
    let mut at = 0;
    while let Some(offset) = memchr(b'\\', &raw[at..]) {
        at += offset;
        if raw.get(at + 1) != Some(&b'"') {
            return true;
        }
        at += 2;
    }
    false
}
