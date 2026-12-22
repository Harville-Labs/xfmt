use memchr::{memchr, memmem};

use super::{
    super::{node::NONE, token::Comment},
    Writer,
};

const MARKERS: [&[u8]; 2] = [b"biome-ignore format", b"prettier-ignore"];

impl Writer<'_> {
    pub(super) fn pending(&self) -> Option<Comment> {
        self.comments.get(self.next_comment).copied()
    }

    /// Whether a comment that is not written yet starts before `position`.
    #[inline]
    pub(super) fn has_comment_before(&self, position: u32) -> bool {
        self.next_comment_start < position
    }

    /// The comments that are not written yet and start before `position`.
    pub(super) fn comments_until(&self, position: u32) -> impl Iterator<Item = Comment> {
        self.comments[self.next_comment..]
            .iter()
            .take_while(move |comment| comment.start < position)
            .copied()
    }

    /// Whether any comment, written or not, starts in the range.
    pub(super) fn has_comment_in(&self, start: u32, end: u32) -> bool {
        let first = self
            .comments
            .partition_point(|comment| comment.start < start);
        self.comments
            .get(first)
            .is_some_and(|comment| comment.start < end)
    }

    pub(super) fn has_line_comment_in(&self, start: u32, end: u32) -> bool {
        let first = self
            .comments
            .partition_point(|comment| comment.start < start);
        self.comments[first..]
            .iter()
            .take_while(|comment| comment.start < end)
            .any(|comment| !comment.is_block)
    }

    fn advance(&mut self) {
        self.next_comment += 1;
        self.next_comment_start = self
            .comments
            .get(self.next_comment)
            .map_or(NONE, |comment| comment.start);
    }

    fn newlines_after(&self, position: u32) -> usize {
        let rest = &self.source[position as usize..];
        rest.iter()
            .take_while(|byte| byte.is_ascii_whitespace())
            .filter(|&&byte| byte == b'\n')
            .count()
    }

    pub(super) fn starts_line(&self, position: u32) -> bool {
        let before = &self.source[..position as usize];
        let last = before
            .iter()
            .rev()
            .find(|byte| !matches!(byte, b' ' | b'\t'));
        last.is_none_or(|&byte| byte == b'\n')
    }

    fn comment(&mut self, comment: Comment) {
        let text = self.slice(comment.start, comment.end);
        if !comment.is_block || memchr(b'\n', text).is_none() {
            let trimmed = text.trim_ascii_end().len() as u32;
            self.doc
                .text(self.source, comment.start, comment.start + trimmed);
            return;
        }
        let is_aligned = text
            .split(|&byte| byte == b'\n')
            .skip(1)
            .all(|line| line.trim_ascii_start().starts_with(b"*"));
        if !is_aligned {
            return self.doc.long_text(self.source, comment.start, comment.end);
        }
        let mut start = comment.start;
        for (index, line) in text.split(|&byte| byte == b'\n').enumerate() {
            let indent = line.len() - line.trim_ascii_start().len();
            let length = line.trim_ascii().len();
            if index > 0 {
                self.doc.hard_line(false);
                self.word(" ");
            }
            let from = start + if index > 0 { indent as u32 } else { 0 };
            self.doc.text(self.source, from, from + length as u32);
            start += line.len() as u32 + 1;
        }
    }

    /// Writes the comments before `position`, each followed by what separated it from the code
    /// after it. Returns whether the last one switches formatting off for that code.
    pub(super) fn leading(&mut self, position: u32) -> bool {
        self.comments_before(position, false)
    }

    /// Like `leading`, for a place that starts a line of its own.
    pub(super) fn leading_on_own_line(&mut self, position: u32) -> bool {
        self.comments_before(position, true)
    }

    fn comments_before(&mut self, position: u32, starts_line: bool) -> bool {
        let mut is_switch = false;
        while let Some(comment) = self.pending().filter(|comment| comment.start < position) {
            self.advance();
            is_switch = self.is_switch(comment);
            let newlines = self.newlines_after(comment.end);
            if self.doc.has_suffix() || !starts_line && self.follows_code(comment) {
                self.doc.suffix(comment.start, comment.end);
                if !comment.is_block {
                    self.doc.break_parent();
                }
                continue;
            }
            self.comment(comment);
            if !comment.is_block || newlines > 0 {
                self.doc.hard_line(newlines > 1);
            } else {
                self.word(" ");
            }
        }
        is_switch
    }

    /// Whether a line comment ends a line that starts with code outside any bracket.
    fn follows_code(&self, comment: Comment) -> bool {
        let before = &self.source[..comment.start as usize];
        let last = before
            .iter()
            .rev()
            .find(|byte| !matches!(byte, b' ' | b'\t'));
        !comment.is_block && !last.is_none_or(|byte| b"\n([{}<>?:=|".contains(byte))
    }

    pub(super) fn is_switch(&self, comment: Comment) -> bool {
        let text = self
            .slice(comment.start + 2, comment.end)
            .trim_ascii_start();
        MARKERS.iter().any(|marker| text.starts_with(marker))
    }

    /// Writes the comments that belong to the code ending at `from`, not to that at `next`.
    #[inline]
    pub(super) fn trailing(&mut self, from: u32, next: u32) {
        if self.has_comment_before(next) {
            self.trailing_comments(from, next, false);
        }
    }

    /// Writes the comments on the line where the last item of a list ends.
    #[inline]
    pub(super) fn trailing_last(&mut self, from: u32, close: u32) {
        if self.has_comment_before(close) {
            self.trailing_comments(from, close, true);
        }
    }

    fn trailing_comments(&mut self, from: u32, until: u32, is_last: bool) {
        let mut from = from;
        while let Some(comment) = self.pending().filter(|comment| comment.start < until) {
            if comment.start < from {
                return self.leftovers(until);
            }
            if self.has_newline(from, comment.start) {
                return;
            }
            let ends_line = !comment.is_block || self.newlines_after(comment.end) > 0;
            if !ends_line && !is_last && self.is_only_space(comment, until) {
                return;
            }
            self.trail(comment);
            from = comment.end;
        }
    }

    /// Whether only spaces and comments lie between a comment and `until`.
    fn is_only_space(&self, comment: Comment, until: u32) -> bool {
        let is_empty = |text: &[u8]| {
            text.iter()
                .all(|byte| byte.is_ascii_whitespace() || *byte == b'(')
        };
        let mut from = comment.end;
        for next in &self.comments[self.next_comment + 1..] {
            if next.start >= until {
                break;
            }
            if !is_empty(self.slice(from, next.start)) {
                return false;
            }
            from = next.end;
        }
        is_empty(self.slice(from, until))
    }

    fn trail(&mut self, comment: Comment) {
        self.advance();
        if comment.is_block && !self.doc.has_suffix() {
            self.word(" ");
            self.comment(comment);
        } else {
            self.doc.suffix(comment.start, comment.end);
            if !comment.is_block {
                self.doc.break_parent();
            }
        }
    }

    /// Writes every comment before `position` after the code that is already written.
    pub(super) fn leftovers(&mut self, position: u32) {
        while let Some(comment) = self.pending().filter(|comment| comment.start < position) {
            if self.starts_line(comment.start) {
                self.advance();
                self.doc.hard_line(self.is_blank_before(comment.start));
                self.comment(comment);
                if !comment.is_block {
                    self.doc.break_parent();
                }
            } else {
                self.trail(comment);
            }
        }
    }

    /// Writes the comments that are alone between two brackets, up to the closing one.
    pub(super) fn dangling(&mut self, close: u32) {
        let mut is_first = true;
        while let Some(comment) = self.pending().filter(|comment| comment.start < close) {
            if !is_first {
                self.doc.hard_line(self.is_blank_before(comment.start));
            }
            is_first = false;
            self.advance();
            self.comment(comment);
        }
    }

    /// Writes the comments between the last item of a block and its closing bracket.
    pub(super) fn closing(&mut self, close: u32) {
        while let Some(comment) = self.pending().filter(|comment| comment.start < close) {
            self.doc.hard_line(self.is_blank_before(comment.start));
            self.advance();
            self.comment(comment);
        }
    }

    /// Writes an empty pair of brackets with the comments inside it, if there are any.
    pub(super) fn empty(&mut self, open: &'static str, close: &'static str, end: u32) {
        self.word(open);
        if self.has_comment_before(end) {
            let is_inline = open == "("
                && self.pending().is_some_and(|comment| comment.is_block)
                && !self.has_newline(self.next_comment_start, end);
            if is_inline {
                self.dangling(end);
            } else {
                self.indented(|w| {
                    w.doc.hard_line(false);
                    w.dangling(end);
                });
                self.doc.hard_line(false);
            }
        }
        self.word(close);
    }

    /// Writes a node exactly as it is in the source, comments included.
    pub(super) fn untouched(&mut self, start: u32, end: u32) {
        while self.has_comment_before(end) {
            self.advance();
        }
        self.doc.long_text(self.source, start, end);
    }

    /// Where `text` first comes after `from`, outside comments, or `from` if it does not.
    pub(super) fn find_after(&self, from: u32, text: &[u8]) -> u32 {
        let first = self
            .comments
            .partition_point(|comment| comment.start < from);
        let mut at = from;
        for comment in &self.comments[first..] {
            if let Some(found) = memmem::find(self.slice(at, comment.start), text) {
                return at + found as u32;
            }
            at = comment.end;
        }
        let rest = &self.source[at as usize..];
        memmem::find(rest, text).map_or(from, |found| at + found as u32)
    }

    /// Runs `write` as if no comment were left, for code that comes after comments which move
    /// past it.
    pub(super) fn postponing(&mut self, write: impl FnOnce(&mut Self)) {
        let next = std::mem::replace(&mut self.next_comment_start, NONE);
        write(self);
        self.next_comment_start = next;
    }

    /// Whether a comment before `position` ends its line.
    pub(super) fn has_line_ending_comment(&self, position: u32) -> bool {
        self.has_comment_before(position)
            && self
                .comments_until(position)
                .any(|comment| !comment.is_block || self.newlines_after(comment.end) > 0)
    }

    /// Where the comments and code of the next item start.
    pub(super) fn next_position(&self, start: u32) -> u32 {
        start.min(self.next_comment_start)
    }
}
