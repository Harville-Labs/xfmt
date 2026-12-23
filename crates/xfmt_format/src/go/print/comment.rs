use super::{Blank, MAX_BREAKS, Position, Printer};
use crate::go::{
    document,
    token::{Comment, Group, Kind},
};

/// A comment as it is written, and where the source had it.
#[derive(Clone, Copy)]
struct Previous {
    is_line: bool,
    line: u32,
}

impl<'a> Printer<'a> {
    /// Gets ready for the next group of comments.
    pub(super) fn next_group(&mut self) {
        let Some(group) = self.lexed.groups.get(self.state.group) else {
            self.state.comment = u32::MAX;
            return;
        };
        self.state.group += 1;
        let comments = self.comments(*group);
        let line = comments[0].line;
        self.state.comment = comments[0].offset;
        self.state.comment_breaks = comments.iter().any(|comment| {
            let text = self.comment_text(*comment);
            comment.line != line || text.starts_with("//") || text.contains('\n')
        });
    }

    fn comments(&self, group: Group) -> &'a [Comment] {
        &self.lexed.comments[group.first as usize..group.end as usize]
    }

    /// Whether the next comments stand before `next` and don't end the statement here.
    pub(super) fn has_comment_before(&self, next: Position) -> bool {
        self.state.comment < next.offset
            && !(self.state.ends_statement && self.state.comment_breaks)
    }

    pub(super) fn comment_size_before(&mut self, next: Position) -> u32 {
        let state = self.state;
        let mut size = 0;
        while self.has_comment_before(next) {
            let comments = self.comments(self.lexed.groups[self.state.group - 1]);
            size += comments
                .iter()
                .map(|text| text.end - text.start)
                .sum::<u32>();
            self.next_group();
        }
        self.state = state;
        size
    }

    /// Writes all comments before `next` along with the blanks that wait.
    pub(super) fn write_comments(&mut self, next: Position, kind: Kind) -> (bool, bool) {
        let mut last = None;
        while self.has_comment_before(next) {
            let group = self.lexed.groups[self.state.group - 1];
            let (first, end) = (group.first as usize, group.end as usize);
            let is_document = self.is_document(group, next, kind);
            let is_rewritten = is_document && {
                let source = self.source;
                let texts = self.lexed.comments[first..end].iter();
                let texts = texts.map(|text| &source[text.start as usize..text.end as usize]);
                self.buffers.document.rewrite(texts)
            };
            if is_rewritten {
                let comment = self.lexed.comments[first];
                let position = self.position_on(comment.offset, comment.line);
                if self.buffers.document.is_empty() {
                    self.write_comment_prefix(position, next, last, kind);
                    self.state.position = next;
                    self.state.written = next;
                    self.next_group();
                    return self.write_comment_suffix(false);
                }
                let document = std::mem::take(&mut self.buffers.document);
                for text in document.comments() {
                    self.write_comment_prefix(position, next, last, kind);
                    self.write_comment(position, text);
                    last = Some(Previous {
                        is_line: text.starts_with("//"),
                        line: position.line,
                    });
                }
                self.buffers.document = document;
            } else {
                for index in first..end {
                    let comment = self.lexed.comments[index];
                    let position = self.position_on(comment.offset, comment.line);
                    let text = self.comment_text(comment);
                    self.write_comment_prefix(position, next, last, kind);
                    self.write_comment(position, text);
                    last = Some(Previous {
                        is_line: text.starts_with("//"),
                        line: position.line,
                    });
                }
            }
            if is_document {
                let comment = self.lexed.comments[end - 1];
                let offset = comment.offset + (comment.end - comment.start);
                self.state.position = self.position_of(offset);
                self.state.written = self.state.position;
                last = Some(Previous {
                    is_line: self.comment_text(comment).starts_with("//"),
                    line: comment.line,
                });
            }
            self.next_group();
        }
        let Some(last) = last else {
            return (false, false);
        };
        self.finish_comments(last, next, kind)
    }

    fn finish_comments(&mut self, last: Previous, next: Position, kind: Kind) -> (bool, bool) {
        let mut needs_break = false;
        let closes_later = |close, open| kind != close || self.state.opened == open;
        if !self.state.keeps_blank
            && !last.is_line
            && last.line == next.line
            && kind != Kind::Comma
            && closes_later(Kind::CloseParenthesis, Kind::OpenParenthesis)
            && closes_later(Kind::CloseBracket, Kind::OpenBracket)
        {
            let has_break = self.state.blanks.has_break();
            if has_break && !self.state.keeps_break && self.state.level == 0 {
                needs_break = true;
            } else {
                self.write_byte(b' ', 1);
            }
        }
        let ends_block = kind == Kind::CloseBrace && !self.state.keeps_break;
        needs_break |= last.is_line || kind == Kind::End || ends_block;
        self.write_comment_suffix(needs_break)
    }

    fn comment_text(&self, comment: Comment) -> &'a str {
        &self.source[comment.start as usize..comment.end as usize]
    }

    /// Whether a group documents the declaration that starts at `next`.
    fn is_document(&self, group: Group, next: Position, kind: Kind) -> bool {
        let comments = self.comments(group);
        let last = comments[comments.len() - 1];
        let end = last.offset + (last.end - last.start) + 1;
        !matches!(kind, Kind::Name | Kind::Import)
            && end == next.offset
            && self
                .position_on(comments[0].offset, comments[0].line)
                .column
                == 1
            && self.position_of(end) == next
    }

    /// Writes the blanks before a comment, and decides which of those that wait go there.
    fn write_comment_prefix(
        &mut self,
        position: Position,
        next: Position,
        previous: Option<Previous>,
        kind: Kind,
    ) {
        if self.buffers.output.is_empty() {
            return;
        }
        let follows_line = previous.is_some_and(|previous| previous.is_line);
        if position.line == self.state.written.line && !follows_line {
            self.write_same_line_prefix(position, next, previous.is_none());
            return;
        }
        let mut dropped_break = false;
        let mut count = 0;
        let blanks = self.state.blanks.all_mut();
        for index in 0..blanks.len() {
            match blanks[index] {
                Blank::Space | Blank::Column => {
                    blanks[index] = Blank::Dropped;
                    continue;
                }
                Blank::Indent => continue,
                Blank::Unindent => {
                    let is_followed = blanks.get(index + 1) == Some(&Blank::Unindent);
                    let is_aligned = kind != Kind::CloseBrace && position.column == next.column;
                    if is_followed || is_aligned {
                        continue;
                    }
                }
                Blank::Line | Blank::Section => {
                    blanks[index] = Blank::Dropped;
                    dropped_break = previous.is_none();
                }
                Blank::Dropped => {}
            }
            count = index;
            break;
        }
        self.write_blanks(count);
        let mut breaks = if self.state.written.line > 0 {
            position.line.saturating_sub(self.state.written.line)
        } else {
            0
        };
        if self.state.indent == 0 && dropped_break {
            breaks += 1;
        }
        if breaks == 0 && follows_line {
            breaks = 1;
        }
        if breaks > 0 {
            self.write_byte(b'\x0c', breaks.min(MAX_BREAKS));
        }
    }

    fn write_same_line_prefix(&mut self, position: Position, next: Position, is_first: bool) {
        let mut has_column = false;
        if is_first {
            let mut count = 0;
            let blanks = self.state.blanks.all_mut();
            for (index, blank) in blanks.iter_mut().enumerate() {
                match blank {
                    Blank::Space => *blank = Blank::Dropped,
                    Blank::Column => has_column = true,
                    Blank::Indent => {}
                    _ => {
                        count = index;
                        break;
                    }
                }
            }
            self.write_blanks(count);
        }
        if !has_column {
            let is_inside = position.line == next.line;
            self.write_byte(if is_inside { b' ' } else { b'\t' }, 1);
        }
    }

    fn write_comment(&mut self, position: Position, text: &str) {
        let indent = self.state.indent;
        if text.starts_with("//line ") && position.column == 1 {
            self.state.indent = 0;
        }
        if text.starts_with("//") {
            self.note_build_line(text);
            self.write_text(position, text.trim_end(), true);
        } else if text.contains('\n') {
            self.write_block_comment(position, text);
        } else {
            self.write_text(position, text, true);
        }
        self.state.indent = indent;
    }

    fn write_block_comment(&mut self, position: Position, text: &str) {
        let is_indented = position.column == 1 && self.state.indent > 0;
        let lines = document::block_lines(text, is_indented);
        let mut position = position;
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                self.write_byte(b'\x0c', 1);
                position = self.state.position;
            }
            if !line.is_empty() {
                self.write_text(position, line.trim_end(), true);
            }
        }
    }

    /// Writes the blanks that are left after a comment.
    fn write_comment_suffix(&mut self, needs_break: bool) -> (bool, bool) {
        let mut needs_break = needs_break;
        let (mut has_break, mut dropped_section) = (false, false);
        for blank in self.state.blanks.all_mut() {
            match blank {
                Blank::Space | Blank::Column => *blank = Blank::Dropped,
                Blank::Line | Blank::Section if needs_break => {
                    needs_break = false;
                    has_break = true;
                }
                Blank::Line | Blank::Section => {
                    dropped_section |= *blank == Blank::Section;
                    *blank = Blank::Dropped;
                }
                Blank::Dropped | Blank::Indent | Blank::Unindent => {}
            }
        }
        self.write_blanks(self.state.blanks.len());
        if needs_break {
            self.write_byte(b'\n', 1);
            has_break = true;
        }
        (has_break, dropped_section)
    }
}
