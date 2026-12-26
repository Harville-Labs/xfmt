use super::{Comment, Id, Kind, Writer};

/// How a comment stands among the code around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// After code, at the end of a line.
    Trailing,
    /// In front of code on the same line.
    Inline,
    OwnLine,
}

impl Writer<'_> {
    fn pending(&self) -> Option<Comment> {
        self.comments().get(self.next_comment).copied()
    }

    pub(super) fn has_comment_before(&self, position: u32) -> bool {
        self.pending()
            .is_some_and(|comment| comment.start < position)
    }

    /// Whether any comment, written or not, starts in the range.
    pub(super) fn has_comment_in(&self, start: u32, end: u32) -> bool {
        let comments = self.comments();
        let first = comments.partition_point(|comment| comment.start < start);
        comments
            .get(first)
            .is_some_and(|comment| comment.start < end)
    }

    pub(super) fn has_comment_in_node(&self, id: Id) -> bool {
        self.has_comment_in(self.tree.first(id).start, self.tree.last(id).end)
    }

    /// Whether a comment stands in a block, which can be empty.
    pub(super) fn has_comment_around(&self, block: Id) -> bool {
        let tokens = self.tree.tokens_of(block);
        let start = self.tree.tokens[tokens.start as usize - 1].end;
        self.has_comment_in(start, self.tree.tokens[tokens.end as usize].start)
    }

    /// Where the code that starts at `start` or a comment before it starts.
    pub(super) fn next_position(&self, start: u32) -> u32 {
        self.pending()
            .map_or(start, |comment| start.min(comment.start))
    }

    fn newlines_after(&self, position: u32) -> usize {
        let rest = self.source[position as usize..].iter();
        let gap = rest.take_while(|byte| byte.is_ascii_whitespace());
        gap.filter(|&&byte| byte == b'\n').count()
    }

    fn follows_code(&self, position: u32) -> bool {
        let before = self.source[..position as usize].iter().rev();
        let mut before = before.skip_while(|byte| matches!(byte, b' ' | b'\t'));
        before.next().is_some_and(|&byte| byte != b'\n')
    }

    fn place(&self, comment: Comment) -> Place {
        let is_at_end = comment.end as usize == self.source.len();
        let ends_line = !comment.is_block || is_at_end || self.newlines_after(comment.end) > 0;
        let closes = matches!(self.peek(), Kind::RightParen | Kind::RightSquare);
        if !ends_line || comment.is_block && closes {
            Place::Inline
        } else if self.follows_code(comment.start) && !self.has_line_suffix && !self.starts_line {
            Place::Trailing
        } else {
            Place::OwnLine
        }
    }

    /// Writes the comments that end the line of the code before them.
    pub(super) fn trailing(&mut self) {
        self.trailing_before(self.token().start);
    }

    pub(super) fn trailing_before(&mut self, next: u32) {
        while let Some(comment) = self.pending()
            && comment.start < next
            && self.place(comment) == Place::Trailing
        {
            self.next_comment += 1;
            self.doc.suffix(comment.start, comment.end);
            self.doc.break_parent();
            self.has_line_suffix |= !comment.is_block;
        }
    }

    /// Ends the line if a comment waits for that.
    pub(super) fn boundary(&mut self) {
        if self.doc.has_suffix() {
            self.doc.boundary();
            self.has_line_suffix = false;
        }
    }

    /// Writes the comments before the code at `position`.
    pub(super) fn leading(&mut self, position: u32) {
        while let Some(comment) = self.pending().filter(|comment| comment.start < position) {
            match self.place(comment) {
                Place::Trailing => self.trailing(),
                Place::Inline => {
                    self.boundary();
                    if !self.is_spaced {
                        self.space();
                    }
                    self.own_comment();
                    let is_last = !self.has_comment_before(position);
                    let is_tight = matches!(
                        self.peek(),
                        Kind::RightParen | Kind::RightSquare | Kind::Comma
                    );
                    if !(is_last && is_tight) {
                        self.space();
                    }
                }
                Place::OwnLine => {
                    if !self.starts_line {
                        self.hard_line(false);
                    }
                    self.own_comment();
                    self.hard_line(self.newlines_after(comment.end) > 1);
                }
            }
        }
    }

    /// Writes the next comment right here.
    pub(super) fn own_comment(&mut self) {
        let Some(comment) = self.pending() else {
            return;
        };
        self.next_comment += 1;
        let text = comment.text(self.source).trim_ascii_end();
        let end = comment.start + text.len() as u32;
        self.doc.long_text(self.source, comment.start, end);
        self.after_text();
        if !comment.is_block {
            self.doc.break_parent();
            self.has_line_suffix = true;
        }
    }

    /// Where the comments start that belong to the `else` at `close` and not to the block before
    /// it, because they aren't indented any deeper.
    pub(super) fn start_of_else(&self, close: u32) -> u32 {
        let column = |position: u32| {
            let before = self.source[..position as usize].iter().rev();
            before.take_while(|&&byte| byte != b'\n').count()
        };
        let comments = &self.comments()[self.next_comment..];
        let count = comments.partition_point(|comment| comment.start < close);
        let is_outer = |comment: &&Comment| {
            self.place(**comment) == Place::OwnLine && column(comment.start) <= column(close)
        };
        let outer = comments[..count].iter().rev().take_while(is_outer);
        outer.last().map_or(close, |comment| comment.start)
    }

    /// Writes the comments between the last item of a list and what closes it.
    pub(super) fn closing(&mut self, close: u32) {
        self.trailing();
        while let Some(comment) = self.pending().filter(|comment| comment.start < close) {
            if self.starts_line {
                self.own_comment();
            } else if self.place(comment) == Place::Inline
                && !self.has_line_suffix
                && !self.doc.has_suffix()
            {
                self.space();
                self.own_comment();
            } else {
                self.hard_line(self.is_blank_before(comment.start));
                self.own_comment();
            }
            self.trailing();
        }
    }
}

impl Writer<'_> {
    /// Whether a comment before `position` that isn't written yet ends its line.
    pub(super) fn has_breaking_comment_before(&self, position: u32) -> bool {
        self.comments()[self.next_comment..]
            .iter()
            .take_while(|comment| comment.start < position)
            .any(|&comment| self.place(comment) != Place::Inline)
    }

    /// Whether a comment that ends its line stands between the items of a list, not in one.
    pub(super) fn has_breaking_comment(&self, id: Id) -> bool {
        let (start, end) = (self.tree.first(id).start, self.tree.last(id).end);
        if !self.has_comment_in(start, end) {
            return false;
        }
        let breaks = |from: u32, until: u32| {
            let comments = self.comments();
            let first = comments.partition_point(|comment| comment.start < from);
            comments[first..]
                .iter()
                .take_while(|comment| comment.start < until)
                .any(|&comment| self.place(comment) != Place::Inline)
        };
        let mut from = start;
        for &item in self.tree.children(id) {
            if breaks(from, self.tree.first(item).start) {
                return true;
            }
            from = self.tree.last(item).end;
        }
        breaks(from, end)
    }
}
