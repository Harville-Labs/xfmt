use memchr::memmem;

use super::{
    event::Kind,
    parse::{Parser, Slot},
    reader::{Stop, fail, flow, is_blank, plain, quoted, skip_spaces, word_end},
    scalar::block_end,
};
use crate::{TEMPLATE, Unformattable};

impl Parser<'_> {
    /// Reads the anchor and tag of a value that starts on a later line.
    pub(super) fn properties(&mut self, start: usize) -> Result<usize, Unformattable> {
        let mut at = start;
        loop {
            let end = word_end(self.source, at);
            self.emit(Kind::Property, at, end);
            at = skip_spaces(self.source, end);
            if !matches!(self.source.get(at), Some(b'&' | b'!')) {
                self.slot = Some(Slot { events: 0 });
                return Ok(end);
            }
        }
    }

    pub(super) fn value(&mut self, start: usize) -> Result<usize, Unformattable> {
        let mut at = start;
        while matches!(self.source.get(at), Some(b'&' | b'!')) {
            let end = word_end(self.source, at);
            self.emit(Kind::Property, at, end);
            let next = skip_spaces(self.source, end);
            if matches!(self.source.get(next), None | Some(b'\n' | b'#')) {
                return Ok(end);
            }
            at = next;
        }
        self.slot = None;
        self.has_root = true;
        let parent = self.stack.last().map(|collection| collection.column);
        match self.source[at] {
            b'|' | b'>' => {
                let (end, column) = block_end(self.source, at, parent)
                    .or_else(|problem| self.refuse(problem.offset, problem.reason))?;
                self.emit(Kind::Block, at, end);
                if let Some(event) = self.events.last_mut() {
                    event.column = column as u32;
                }
                Ok(end)
            }
            b'[' | b'{' => {
                let is_template = matches!(self.source.get(at + 1), Some(b'{' | b'%'));
                if is_template && self.source[at] == b'{' {
                    return fail(at, TEMPLATE);
                }
                let end = flow(self.source, at)
                    .or_else(|problem| self.refuse(problem.offset, problem.reason))?;
                if self.has_template && has_template_outside_quotes(&self.source[at..end]) {
                    return fail(at, TEMPLATE);
                }
                self.check_depth(at, end, parent);
                self.emit(Kind::Flow, at, end);
                Ok(end)
            }
            b'"' | b'\'' => {
                let end = quoted(self.source, at)
                    .or_else(|problem| self.refuse(problem.offset, problem.reason))?;
                self.check_depth(at, end, parent);
                self.check_root(at, end)?;
                self.emit(Kind::Scalar, at, end);
                Ok(end)
            }
            b'*' => {
                let end = word_end(self.source, at);
                if self.source[end - 1] == b':' {
                    return self.refuse(end - 1, "the name of an alias ends in `:`");
                }
                self.emit(Kind::Scalar, at, end);
                Ok(end)
            }
            _ => self.plain_value(at, parent),
        }
    }

    /// Reads a plain scalar and the lines that continue it.
    fn plain_value(&mut self, start: usize, parent: Option<usize>) -> Result<usize, Unformattable> {
        let (mut end, mut next, mut stop) = plain(self.source, start);
        loop {
            if stop == Stop::Colon {
                return self.refuse(next, "a value has a `: ` in it");
            }
            if stop == Stop::Comment {
                break;
            }
            let mut line = next + 1;
            let text = loop {
                let text = skip_spaces(self.source, line);
                if self.source.get(text) != Some(&b'\n') {
                    break text;
                }
                line = text + 1;
            };
            let column = text - line;
            let is_marker = column == 0
                && matches!(self.source.get(text..text + 3), Some(b"---" | b"..."))
                && is_blank(self.source.get(text + 3));
            let is_deeper = parent.is_none_or(|parent| column > parent);
            if text >= self.source.len() || !is_deeper || is_marker || self.source[text] == b'#' {
                break;
            }
            if self.source[line..text].contains(&b'\t') {
                return self.refuse(line, "a tab is used as indentation");
            }
            (end, next, stop) = plain(self.source, text);
        }
        self.check_plain(start, end)?;
        self.check_root(start, end)?;
        self.emit(Kind::Scalar, start, end);
        Ok(end)
    }

    /// Remembers the value if one of its lines is not deeper than the key or dash it belongs to.
    fn check_depth(&mut self, start: usize, end: usize, parent: Option<usize>) {
        let Some(parent) = parent else { return };
        let text = &self.source[start..end];
        let is_shallow = memchr::memchr_iter(b'\n', text).any(|newline| {
            let line = &text[newline + 1..];
            let spaces = line.iter().take_while(|&&byte| byte == b' ').count();
            spaces <= parent && line.get(skip_spaces(line, 0)) != Some(&b'\n')
        });
        if is_shallow {
            self.shallow = self.shallow.or(Some(start));
        }
    }

    /// Checks that no line of a whole document would become `---` or `...` at the page edge.
    fn check_root(&self, start: usize, end: usize) -> Result<(), Unformattable> {
        let mut lines = self.source[start..end].split(|&byte| byte == b'\n');
        let is_marker = |line: &[u8]| {
            let line = line.trim_ascii_start();
            (line.starts_with(b"---") || line.starts_with(b"...")) && is_blank(line.get(3))
        };
        if self.stack.is_empty() && lines.any(is_marker) {
            return self.refuse(
                start,
                "text in a document looks like the end of the document",
            );
        }
        Ok(())
    }

    /// Checks the first character of a plain scalar, and looks for template code.
    pub(super) fn check_plain(&self, start: usize, end: usize) -> Result<(), Unformattable> {
        if self.source.get(end) == Some(&b'\t') {
            return self.refuse(end, "a tab follows a value that has no quotes");
        }
        let text = &self.source[start..end];
        let is_indicator = match text.first() {
            None | Some(b',' | b'[' | b']' | b'{' | b'}' | b'#' | b'%' | b'@' | b'`') => true,
            Some(b'-' | b'?' | b':') => is_blank(text.get(1)),
            _ => false,
        };
        if is_indicator {
            return self.refuse(start, "a value starts with a character that needs quotes");
        }
        if self.has_template && has_template(text) {
            return fail(start, TEMPLATE);
        }
        Ok(())
    }
}

/// Finds `{{` and `{%`, but not the `${{` of GitHub Actions, which is part of the value.
pub(super) fn has_template(text: &[u8]) -> bool {
    memmem::find_iter(text, b"{%").next().is_some()
        || memmem::find_iter(text, b"{{").any(|at| at == 0 || text[at - 1] != b'$')
}

fn has_template_outside_quotes(text: &[u8]) -> bool {
    let mut at = 0;
    while let Some(offset) = memchr::memchr3(b'"', b'\'', b'{', &text[at..]) {
        at += offset;
        if text[at] == b'{' {
            if matches!(text.get(at + 1), Some(b'{' | b'%')) {
                return true;
            }
            at += 1;
        } else {
            at = quoted(text, at).unwrap_or(at + 1);
        }
    }
    false
}
