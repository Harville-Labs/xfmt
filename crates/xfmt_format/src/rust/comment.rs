use super::{
    token::{Comment, Kind},
    writer::Writer,
};

impl Writer<'_> {
    pub(super) fn comment(&mut self, comment: Comment, indent: usize) {
        self.commented += 1;
        let text = comment.text(self.source);
        self.comment_text(text, indent);
    }

    /// Writes a comment with the lines after the first moved along with it.
    pub(super) fn comment_text(&mut self, text: &[u8], indent: usize) {
        let mut lines = text.split(|&byte| byte == b'\n');
        let is_starred = lines
            .clone()
            .skip(1)
            .all(|line| line.trim_ascii().starts_with(b"*"));
        if !is_starred {
            self.moved_lines(text, &[], indent);
            return;
        }
        self.put(lines.next().unwrap_or(text).trim_ascii());
        for line in lines {
            self.new_line(indent);
            if indent > 0 || line[0] != b'*' {
                self.put(b" ");
            }
            self.put(line.trim_ascii());
        }
    }

    /// Writes lines moved so that the least indented one is at `margin`. Lines that a string
    /// starts or ends on stay where they are. `strings` holds where each one is in the text.
    pub(super) fn moved_lines(&mut self, text: &[u8], strings: &[(usize, usize)], margin: usize) {
        let lines = || {
            let mut start = 0;
            text.split(|&byte| byte == b'\n').map(move |line| {
                let end = start + line.len();
                let next = strings.partition_point(|string| string.1 <= start);
                let starts_in = strings.get(next).is_some_and(|string| string.0 < start);
                let ends = strings.partition_point(|string| string.1 <= end);
                let ends_in = strings.get(ends).is_some_and(|string| string.0 < end);
                start = end + 1;
                (line, starts_in, ends_in)
            })
        };
        let is_movable = |&(line, starts_in, ends_in): &(&[u8], bool, bool)| {
            !line.trim_ascii().is_empty() && !starts_in && !ends_in
        };
        let columns = lines()
            .skip(1)
            .filter(is_movable)
            .map(|(line, ..)| self.indentation(line));
        let least = columns.min().unwrap_or(0);
        let mut keeps = false;
        for (index, (line, _, ends_in)) in lines().enumerate() {
            let content = line.trim_ascii();
            if index == 0 {
                self.put(line.trim_ascii_end());
            } else if keeps || ends_in {
                self.new_line(0);
                self.put(line);
            } else if content.is_empty() {
                self.new_line(0);
            } else {
                self.new_line(margin + self.indentation(line).saturating_sub(least));
                self.put(content);
            }
            keeps = ends_in;
        }
    }

    /// Writes the comments before a token and leaves the cursor where the token goes, on a line
    /// of its own.
    pub(super) fn lead(&mut self, at: u32, indent: usize, opens: bool) {
        let comments = self.unwritten_comments(at);
        self.comments_in_lines(comments, indent, opens);
        let is_first = opens && comments.is_empty();
        if self.token(at).lines > 1 && !is_first {
            self.blank_line();
        }
        if !self.out.is_empty() {
            self.new_line(indent);
        }
    }

    /// The number of comments before the token that comes before this one.
    pub(super) fn comment_index(&self, at: u32) -> u32 {
        at.checked_sub(1).map_or(0, |at| self.token(at).comments)
    }

    /// Writes comments that follow something, each where it was: at the end of the line or on
    /// lines of their own.
    pub(super) fn comments_in_lines(&mut self, comments: &[Comment], indent: usize, opens: bool) {
        for (index, &comment) in comments.iter().enumerate() {
            let is_first = opens && index == 0;
            if comment.lines == 0 && !is_first && !self.out.is_empty() {
                self.put(b" ");
            } else if !self.out.is_empty() {
                if comment.lines > 1 && !is_first {
                    self.blank_line();
                }
                self.new_line(indent);
            }
            self.comment(comment, indent);
        }
    }

    /// Writes the space or the line break before the body of an item, and any comments there
    /// that a `where` clause did not take.
    pub(super) fn before_body(&mut self, open: u32, has_clause: bool, breaks: bool, indent: usize) {
        let comments = if has_clause {
            &[][..]
        } else {
            self.comments_before(open)
        };
        self.comments_in_lines(comments, indent, false);
        if breaks || !comments.is_empty() && self.token(open).lines > 0 {
            self.new_line(indent);
        } else {
            self.put(b" ");
        }
    }

    /// Whether the comments are about the `else` after the brace, which is so when they are no
    /// deeper than the brace.
    fn belongs_to_else(&self, comments: &[Comment], close: u32) -> bool {
        let precedes_else = || self.token(close + 1).kind == Kind::Else;
        comments
            .first()
            .is_some_and(|comment| comment.lines > 0 && precedes_else())
            && comments.iter().all(|comment| {
                self.source_column(comment.start) <= self.source_column(self.token(close).start)
            })
    }

    fn source_column(&self, at: u32) -> usize {
        let before = &self.source[..at as usize];
        let line = memchr::memrchr(b'\n', before).map_or(0, |end| end + 1);
        self.indentation(&before[line..])
    }

    /// Writes the comments before a closing brace, then the brace on its own line.
    pub(super) fn close_block(&mut self, close: u32, inner: usize, outer: usize, opens: bool) {
        let comments = self.unwritten_comments(close);
        if !opens && self.belongs_to_else(comments, close) {
            self.comments_in_lines(comments, outer, opens);
        } else {
            self.comments_in_lines(comments, inner, opens);
        }
        self.new_line(outer);
        self.put(b"}");
    }

    /// Counts the columns that a line starts with, where a tab counts as one level.
    fn indentation(&self, line: &[u8]) -> usize {
        let mut width = 0;
        for byte in line {
            match byte {
                b' ' => width += 1,
                b'\t' => width += self.step(),
                _ => break,
            }
        }
        width
    }
}
