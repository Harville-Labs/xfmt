use memchr::{memchr, memchr_iter};
use xfmt_layout::write_spaces;

use super::{
    line::column,
    page::Page,
    parse::may_continue_comment,
    token::{Kind, Token},
};

/// How far the lines of a comment can move, however narrow a line has to be.
const MOST_COLUMNS: usize = 100;

/// A comment that ends an output line, and so can be lined up with its neighbours.
#[derive(Debug, Clone, Copy)]
pub(super) struct Trailing {
    pub token: u32,
    /// Where the comment starts in the output, and in which column.
    pub at: usize,
    pub column: usize,
    pub width: usize,
    /// Line feeds just before the comment in the output.
    pub newlines: u8,
    pub follows_comment: bool,
    /// Whether it only follows the closing brace of a block.
    pub ends_scope: bool,
}

/// Writes a comment, moving the lines of a long one along with its start.
pub(super) fn write(page: &mut Page, at: usize) {
    let token = &page.tokens[at];
    let text = token.text(page.source).trim_ascii_end();
    if token.kind == Kind::LineComment {
        line_comment(text, page.out);
    } else if memchr(b'\n', text).is_none() {
        page.out.extend_from_slice(text);
    } else {
        let most = page.widths.line.max(MOST_COLUMNS);
        let from = column(page.source, token).min(most);
        block_comment(text, from, page.column.min(most), page.out);
    }
}

fn line_comment(text: &[u8], out: &mut Vec<u8>) {
    const PREFIXES: [&[u8]; 6] = [b"///<", b"//!<", b"///", b"//!", b"//:", b"//"];
    let prefix = PREFIXES.iter().find(|prefix| text.starts_with(prefix));
    let (prefix, words) = text.split_at(prefix.map_or(2, |prefix| prefix.len()));
    out.extend_from_slice(prefix);
    if words
        .first()
        .is_some_and(|&byte| byte.is_ascii_alphanumeric() || byte == b'#')
    {
        out.push(b' ');
    }
    out.extend_from_slice(words);
}

fn block_comment(text: &[u8], from: usize, to: usize, out: &mut Vec<u8>) {
    let mut lines = text.split(|&byte| byte == b'\n');
    out.extend_from_slice(lines.next().unwrap_or_default().trim_ascii_end());
    let is_starred = lines
        .clone()
        .all(|line| line.trim_ascii_start().starts_with(b"*"));
    let (second_column, second) = indentation(lines.clone().next().unwrap_or_default());
    let is_flush = second.starts_with(b"**") && second_column == from;
    for line in lines {
        out.push(b'\n');
        let (indent, line) = indentation(line.trim_ascii_end());
        if line.is_empty() {
            continue;
        }
        let indent = if is_starred {
            to + usize::from(!is_flush)
        } else {
            (indent + to).saturating_sub(from)
        };
        write_spaces(out, indent);
        out.extend_from_slice(line);
    }
}

fn indentation(line: &[u8]) -> (usize, &[u8]) {
    let mut column = 0;
    for (at, &byte) in line.iter().enumerate() {
        match byte {
            b' ' => column += 1,
            b'\t' => column = (column / 8 + 1) * 8,
            _ => return (column, &line[at..]),
        }
    }
    (0, &[])
}

#[derive(Debug, Clone, Copy)]
struct Group {
    start: usize,
    end: usize,
    least: usize,
    most: usize,
}

/// Lines up comments that end neighbouring lines.
pub(super) fn align(
    source: &[u8],
    tokens: &[Token],
    trailing: &[Trailing],
    line_width: usize,
    out: &mut Vec<u8>,
    spare: &mut Vec<u8>,
) {
    spare.clear();
    let mut written = 0;
    let mut group = Group {
        start: 0,
        end: 0,
        least: 0,
        most: usize::MAX,
    };
    let mut breaks_next = true;
    for (index, comment) in trailing.iter().enumerate() {
        let most = line_width.saturating_sub(comment.width).max(comment.column);
        let follows = index > group.start && {
            let between = &out[trailing[index - 1].at..comment.at];
            memchr_iter(b'\n', between).take(2).count() == 1
        };
        let joins = !breaks_next
            && !comment.ends_scope
            && follows
            && (comment.newlines == 0 || {
                let at = comment.token as usize;
                let is_further = || {
                    trailing[index - 1].column <= comment.column
                        || column(source, &tokens[at - 1]) <= column(source, &tokens[at])
                };
                comment.follows_comment && may_continue_comment(tokens, at) && is_further()
            })
            && comment.column <= group.most
            && most >= group.least;
        if joins {
            group.end = index + 1;
            group.least = group.least.max(comment.column);
            group.most = group.most.min(most);
        } else {
            shift(
                &trailing[group.start..group.end],
                group.least,
                out,
                spare,
                &mut written,
            );
            let start = index + usize::from(comment.ends_scope);
            group = Group {
                start,
                end: index + 1,
                least: comment.column,
                most,
            };
        }
        breaks_next = comment.newlines > 1 || comment.newlines == 1 && group.start == index;
    }
    shift(
        &trailing[group.start..group.end],
        group.least,
        out,
        spare,
        &mut written,
    );
    if written > 0 {
        spare.extend_from_slice(&out[written..]);
        std::mem::swap(out, spare);
    }
}

fn shift(
    comments: &[Trailing],
    column: usize,
    out: &[u8],
    spare: &mut Vec<u8>,
    written: &mut usize,
) {
    for comment in comments.iter().filter(|comment| comment.column < column) {
        spare.extend_from_slice(&out[*written..comment.at]);
        write_spaces(spare, column - comment.column);
        *written = comment.at;
    }
}
