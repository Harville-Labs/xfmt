use memchr::memmem;

use super::{Canonical, INDENT, LIMIT, LINE_START, Place, Reader};
use crate::python::{
    head::Head,
    lex::{BLANK, CLASS, End},
    token::Kind,
};

impl Reader<'_> {
    pub(super) fn ends_line(&self) -> bool {
        let next = self.byte(self.at);
        next == b'\n' || next == b' ' && self.byte(self.at + 1) == b' '
    }

    /// Moves to the next line inside brackets. Only a bracket with one element per line, each
    /// followed by a comma, is covered.
    pub(super) fn newline(&mut self, end: usize) -> Option<()> {
        if self.needs_operator || !self.line_fits(end) {
            return None;
        }
        if self.previous.opens() && !self.current.exploded {
            self.current.header = (end - self.line_start) as u32;
            self.explode()?;
        } else if !self.current.exploded {
            return None;
        } else if self.previous == Kind::Comma {
            if self.current.is_shared {
                return None;
            }
            self.current.has_lines = true;
        } else if self.joins_next_string() {
            let has_prefix = !matches!(self.byte(self.first), b'"' | b'\'');
            self.current.strings += (end - self.first - 2 - usize::from(has_prefix)) as u32;
            self.current.tokens = 0;
            self.previous = LINE_START;
        } else {
            self.leave_contents(end)?;
        }
        self.next_line(end)
    }

    pub(super) fn line_fits(&mut self, end: usize) -> bool {
        let length = end - self.line_start;
        let had_to_break = self.joined.take().is_none_or(|before| {
            let lines = &self.source[self.line_start.saturating_sub(before + 2 * LIMIT)..end];
            before + length - self.indent > LIMIT && lines.is_ascii()
        });
        length <= LIMIT && had_to_break
    }

    pub(super) fn next_line(&mut self, end: usize) -> Option<()> {
        let mut start = end + 1;
        loop {
            let rest = &self.source[start.min(self.source.len())..];
            let blanks = rest.iter().position(|&byte| byte != b' ')?;
            self.line_start = start;
            self.at = start + blanks;
            self.first = self.at;
            let byte = rest[blanks];
            if byte == b'#' {
                if blanks != self.indent || !self.takes_comment() {
                    return None;
                }
                self.current.has_lines = true;
                start = self.comment_end(self.at)? + 1;
                continue;
            }
            if matches!(byte, b')' | b']' | b'}') {
                self.indent -= INDENT;
                if self.previous != Kind::Comma && !self.current.is_left {
                    return None;
                }
            } else if self.current.is_left {
                return None;
            }
            return (blanks == self.indent && byte != b'\n').then_some(());
        }
    }

    /// Whether a comment may have the next line to itself.
    pub(super) fn takes_comment(&self) -> bool {
        let outer = self.buffers.outer[self.depth - 1];
        let stands_alone = outer.place == Place::Statement || outer.exploded;
        self.previous == Kind::Comma || self.previous.opens() && stands_alone
    }

    /// Returns where a comment ends if it needs no change.
    pub(super) fn comment_end(&self, start: usize) -> Option<usize> {
        let rest = &self.source[start..];
        let length = memchr::memchr(b'\n', rest).unwrap_or(rest.len());
        let is_tidy = length == 1
            || matches!(rest[1], b' ' | b'#' | b'!' | b':' | b'\'' | b'|')
                && CLASS[usize::from(rest[length - 1])] != BLANK;
        is_tidy.then_some(start + length)
    }

    /// Returns where a comment after two spaces ends.
    pub(super) fn comment_after(&self, gap: usize) -> Option<usize> {
        if self.byte(gap + 1) != b' ' || self.byte(gap + 2) != b'#' {
            return None;
        }
        self.comment_end(gap + 2)
    }

    pub(super) fn header_end(&mut self) -> Option<Canonical> {
        let mut end = self.at;
        let is_definition = matches!(self.head, Head::Def | Head::Class);
        if is_definition && self.source[end..].starts_with(b" ...\n") {
            return self.finish(end + 4, End::Header, true);
        }
        if self.byte(end) == b' ' {
            if self.joined.is_some() {
                return None;
            }
            end = self.comment_after(end)?;
        } else if self.byte(end) != b'\n' {
            return None;
        }
        if is_definition {
            let rest = &self.source[end..];
            let next = rest.iter().find(|byte| !byte.is_ascii_whitespace());
            if next == Some(&b'.') {
                return None;
            }
        }
        self.finish(end, End::Header, false)
    }

    pub(super) fn end(&mut self, end: usize) -> Option<Canonical> {
        if self.head.is_compound() || self.previous == Kind::Comma || self.needs_operator {
            return None;
        }
        self.finish(end, End::Newline, false)
    }

    pub(super) fn finish(&mut self, end: usize, end_kind: End, is_stub: bool) -> Option<Canonical> {
        let is_string = self.count == 1 && self.previous == Kind::String;
        let changes_kept_text = !self.buffers.quotes.is_empty()
            && [&b"fmt:"[..], b"yapf:"]
                .iter()
                .any(|word| memmem::find(&self.source[self.at..end], word).is_some());
        (self.line_fits(end) && !is_string && !changes_kept_text).then_some(Canonical {
            head: self.head,
            end_kind,
            end,
            is_stub,
        })
    }
}
