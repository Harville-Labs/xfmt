use memchr::{memchr, memrchr};
use xfmt_layout::{display_width, write_spaces};

use super::{
    comments::{self, Trailing},
    directive::Directives,
    line::{Line, List},
    token::{Kind, Role, Token},
};
use crate::Widths;

/// How far back a line that only closes a scope can start.
const CLOSING_LINE: usize = 200;

/// Writes lines out, breaking those that are too wide.
pub(super) struct Page<'a> {
    pub source: &'a [u8],
    pub tokens: &'a [Token],
    pub lines: &'a [Line],
    pub lists: &'a [List],
    pub out: &'a mut Vec<u8>,
    pub trailing: &'a mut Vec<Trailing>,
    pub directives: &'a mut Directives,
    pub column: usize,
    pub is_cpp: bool,
    pub widths: Widths,
    pub hug: bool,
    /// The comment that was just written, if any.
    pub pending: Option<Trailing>,
    /// Whether a comment ended the last output line.
    pub after_comment: bool,
    /// Line feeds written since the last token.
    pub fresh_lines: u8,
    /// How many ranges are being broken inside each other.
    pub breaks: usize,
}

impl Page<'_> {
    pub fn newline(&mut self, indent: usize, is_blank: bool) {
        self.end_line();
        self.out.push(b'\n');
        self.fresh_lines = 1;
        if is_blank {
            self.out.push(b'\n');
            self.fresh_lines = 2;
        }
        write_spaces(self.out, indent);
        self.column = indent;
    }

    pub fn is_fresh(&self) -> bool {
        self.fresh_lines > 0
    }

    /// Whether `from..=to` can stay on one line that has `tail` more columns to hold.
    pub fn fits(&self, from: usize, to: usize, tail: usize) -> bool {
        let space = usize::from(!self.is_fresh() && self.tokens[from].space);
        self.is_whole(from, to)
            && self.column + space + self.width(from, to) + tail <= self.widths.line
    }

    pub fn is_whole(&self, from: usize, to: usize) -> bool {
        self.tokens[from].forced == self.tokens[to].forced
    }

    pub fn width(&self, from: usize, to: usize) -> usize {
        let last = &self.tokens[to];
        (last.offset + last.width).saturating_sub(self.tokens[from].offset) as usize
    }

    /// Writes one token, after the break or space it needs.
    pub fn put(&mut self, at: usize, indent: usize) {
        let token = self.tokens[at];
        if token.must_break && !self.is_fresh() {
            self.newline(indent, token.newlines > 1);
        }
        if token.is_island() {
            return self.island(at);
        }
        if token.space && !self.is_fresh() {
            self.out.push(b' ');
            self.column += 1;
        }
        if token.is_comment() {
            return self.comment(at);
        }
        self.pending = None;
        self.fresh_lines = 0;
        let text = token.text(self.source);
        self.out.extend_from_slice(text);
        self.column += token.width as usize;
        if token.kind == Kind::String
            && let Some(newline) = memrchr(b'\n', text)
        {
            self.column = display_width(&text[newline + 1..]);
        }
    }

    fn comment(&mut self, at: usize) {
        let (start, column) = (self.out.len(), self.column);
        comments::write(self, at);
        let written = &self.out[start..];
        let end = memchr(b'\n', written);
        let width = display_width(&written[..end.unwrap_or(written.len())]);
        let last = memrchr(b'\n', written).map(|newline| display_width(&written[newline + 1..]));
        self.column = last.unwrap_or(column + width);
        self.pending = Some(Trailing {
            token: at as u32,
            at: start,
            column,
            width: if end.is_none() {
                width
            } else {
                self.widths.line
            },
            newlines: self.fresh_lines,
            follows_comment: self.after_comment,
            ends_scope: self.fresh_lines == 0 && self.closes_scope(start),
        });
        self.fresh_lines = 0;
    }

    /// Notes whether a comment ends the output line that is now complete.
    pub fn end_line(&mut self) {
        let comment = self.pending.take();
        self.after_comment = comment.is_some();
        self.trailing.extend(comment);
    }

    /// Whether the output line before `end` starts by closing a brace and holds nothing more.
    fn closes_scope(&self, end: usize) -> bool {
        let nearby = &self.out[end.saturating_sub(CLOSING_LINE)..end];
        let start = memrchr(b'\n', nearby).map_or(0, |newline| newline + 1);
        let line = nearby[start..].trim_ascii();
        line.starts_with(b"}") && line.iter().all(|byte| matches!(byte, b'}' | b')' | b';'))
    }

    fn island(&mut self, at: usize) {
        let token = self.tokens[at];
        if self.is_fresh() {
            let last = self.out.iter().rposition(|&byte| byte != b' ');
            self.out.truncate(last.map_or(0, |last| last + 1));
        }
        let start = self.out.len();
        if token.is_directive() {
            self.directives
                .write(self.source, token, self.is_cpp, self.widths, self.out);
        } else {
            self.out.extend_from_slice(token.text(self.source));
        }
        let line = memrchr(b'\n', &self.out[start..]).map_or(start, |newline| start + newline + 1);
        self.column = display_width(&self.out[line..]);
        self.pending = None;
        self.fresh_lines = 0;
    }

    /// Writes `from..=to` without breaks of its own choice.
    pub fn flat(&mut self, from: usize, to: usize, indent: usize) {
        let mut wrap = indent;
        let mut at = from;
        while at <= to {
            self.put(at, wrap);
            let token = self.tokens[at];
            if token.kind == Kind::OpenBrace && token.role == Role::LambdaBrace {
                self.block(at, indent);
                at = token.mate as usize + 1;
                continue;
            }
            if !token.is_comment() && !token.is_island() {
                wrap = indent + self.widths.indent;
            }
            at += 1;
        }
    }
}
