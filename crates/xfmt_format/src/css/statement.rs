use super::{
    BYTE_ORDER_MARK, MAX_DEPTH,
    lex::{comment_end, is_space, string_end},
};
use crate::{TEMPLATE, Unformattable};

/// What ends a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Semicolon,
    /// The `{` of a block.
    Block,
    /// The `}` of the block around it, or the end of the file.
    Outside,
}

pub(super) fn fail<T>(offset: usize, reason: &'static str) -> Result<T, Unformattable> {
    Err(Unformattable { offset, reason })
}

/// Whether the statement at a place sets a custom property, whose value can hold a block.
fn is_custom_property(source: &[u8], start: usize) -> bool {
    let rest = &source[start..];
    let ends_name = |byte: &u8| matches!(byte, b':' | b'{' | b'}' | b';' | b'(' | b'\n');
    rest.starts_with(b"--")
        && rest
            .iter()
            .position(ends_name)
            .is_some_and(|end| rest[end] == b':')
}

/// Finds the end of the statement that starts at a place, and what ends it. Comments after the
/// last declaration of a block, which has no `;`, are not a part of it.
fn find_end(source: &[u8], start: usize) -> Result<(usize, End), Unformattable> {
    let mut depth = 0usize;
    let mut braces = 0usize;
    let mut first_open = start;
    let can_hold_block = is_custom_property(source, start);
    let mut at = start;
    let mut text_end = start;
    while let Some(&byte) = source.get(at) {
        if !is_space(byte) && !source[at..].starts_with(b"/*") && byte != b'}' {
            text_end = at + 1;
        }
        match byte {
            b'"' | b'\'' => {
                let Some(end) = string_end(source, at) else {
                    return fail(at, "a string is not closed");
                };
                at = end;
                text_end = end;
                continue;
            }
            b'/' if source.get(at + 1) == Some(&b'*') => {
                let Some(end) = comment_end(source, at) else {
                    return fail(at, "a comment is not closed");
                };
                at = end;
                continue;
            }
            b'\\' => {
                at += 1;
                text_end = (at + 1).min(source.len());
            }
            b'(' | b'[' => {
                if depth == 0 {
                    first_open = at;
                }
                depth += 1;
                if opens_raw_url(source, at) {
                    let Some(end) = raw_url_end(source, at) else {
                        return fail(at, "a bracket is not closed");
                    };
                    at = end;
                    continue;
                }
            }
            b'<' | b'-' if is_markup_comment(&source[at..]) => {
                return fail(at, "`<!--` and `-->` don't make a comment in CSS");
            }
            b')' | b']' => {
                if depth == 0 {
                    return fail(at, "a closing bracket has no opening one");
                }
                depth -= 1;
            }
            b'{' if can_hold_block || depth > 0 => braces += 1,
            b'}' if braces > 0 => {
                braces -= 1;
                text_end = at + 1;
            }
            b'{' => return Ok((at, End::Block)),
            b'}' if depth == 0 => return Ok((text_end, End::Outside)),
            b'}' => return fail(first_open, "a bracket is not closed"),
            b';' if depth == 0 && braces == 0 => return Ok((at, End::Semicolon)),
            _ => {}
        }
        at += 1;
    }
    if depth > 0 {
        return fail(first_open, "a bracket is not closed");
    }
    if braces > 0 {
        return fail(start, "a block is not closed");
    }
    Ok((text_end, End::Outside))
}

fn is_markup_comment(rest: &[u8]) -> bool {
    rest.starts_with(b"<!--") || rest.starts_with(b"-->")
}

/// Whether a bracket is the one of a `url(` without quotes.
fn opens_raw_url(source: &[u8], open: usize) -> bool {
    let name = open.checked_sub(3).map(|start| &source[start..open]);
    let mut inside = source[open + 1..].iter().filter(|byte| !is_space(**byte));
    name.is_some_and(|name| name.eq_ignore_ascii_case(b"url"))
        && !matches!(inside.next(), Some(b'"' | b'\''))
}

fn raw_url_end(source: &[u8], open: usize) -> Option<usize> {
    let mut at = open + 1;
    loop {
        match source.get(at)? {
            b'\\' => at += 2,
            b')' => return Some(at),
            _ => at += 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceKind {
    Comment,
    Statement(End),
    /// The `}` that ends a block.
    Close,
}

/// A comment, a declaration, the part of a rule before its block, or the end of a block.
#[derive(Debug, Clone, Copy)]
pub struct Piece<'a> {
    pub kind: PieceKind,
    pub start: usize,
    /// Without the space around it, nor the `;` or the `{` after it.
    pub text: &'a [u8],
    /// The line breaks before it.
    pub newlines: usize,
}

/// Splits a style sheet into pieces.
#[derive(Debug, Clone, Copy)]
pub struct Sheet<'a> {
    pub(super) source: &'a [u8],
    pub(super) at: usize,
    pub(super) depth: usize,
}

impl<'a> Sheet<'a> {
    pub fn new(source: &'a [u8]) -> Self {
        let has_mark = source.starts_with(BYTE_ORDER_MARK);
        Self {
            source,
            at: if has_mark { BYTE_ORDER_MARK.len() } else { 0 },
            depth: 0,
        }
    }

    fn skip_space(&mut self) -> usize {
        let mut newlines = 0;
        while let Some(&byte) = self.source.get(self.at) {
            let is_empty_statement = byte == b';' && self.depth > 0;
            if !is_space(byte) && !is_empty_statement {
                break;
            }
            newlines += usize::from(byte == b'\n');
            self.at += 1;
        }
        newlines
    }

    /// Returns the next piece, or `None` at the end.
    pub fn next_piece(&mut self) -> Result<Option<Piece<'a>>, Unformattable> {
        let newlines = self.skip_space();
        let start = self.at;
        let rest = &self.source[start..];
        let (kind, end) = match rest.first() {
            None if self.depth > 0 => return fail(start, "a block is not closed"),
            None => return Ok(None),
            Some(b'}') if self.depth == 0 => {
                return fail(start, "a closing brace has no opening one");
            }
            Some(b'}') => {
                self.depth -= 1;
                self.at += 1;
                (PieceKind::Close, self.at)
            }
            Some(b';') => {
                return fail(start, "a semicolon outside a block turns off the next rule");
            }
            Some(b'/') if rest.starts_with(b"/*") => {
                let Some(end) = comment_end(self.source, start) else {
                    return fail(start, "a comment is not closed");
                };
                self.at = end;
                (PieceKind::Comment, end)
            }
            Some(b'{') => {
                return if rest.starts_with(b"{{") || rest.starts_with(b"{%") {
                    fail(start, TEMPLATE)
                } else {
                    fail(start, "a block has no selector")
                };
            }
            Some(_) => {
                let (end, closer) = find_end(self.source, start)?;
                self.at = end;
                match closer {
                    End::Semicolon => self.at += 1,
                    End::Block => {
                        self.at += 1;
                        self.depth += 1;
                        if self.depth > MAX_DEPTH {
                            return fail(start, "the blocks are nested too deeply");
                        }
                    }
                    End::Outside => {}
                }
                (PieceKind::Statement(closer), end)
            }
        };
        Ok(Some(Piece {
            kind,
            start,
            text: trim_end(&self.source[start..end]),
            newlines,
        }))
    }
}

/// Removes the space at the end, but not one that ends an escape.
fn trim_end(text: &[u8]) -> &[u8] {
    let trimmed = text.trim_ascii_end();
    if trimmed.ends_with(b"\\") {
        &text[..(trimmed.len() + 1).min(text.len())]
    } else {
        trimmed
    }
}
