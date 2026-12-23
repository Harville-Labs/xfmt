use super::{
    area::{Area, TooWide, Written},
    token::{Comment, Kind},
    tree::{IN_MACRO, Id},
    writer::Writer,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tactic {
    /// Everything on one line.
    Row,
    /// Each item on its own line.
    Column,
    /// As many items on each line as fit.
    Fill,
    /// This many items on the first line, one alone, and the rest on the last line.
    Message(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trailing {
    Always,
    InColumn,
    Never,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct List<'t> {
    pub(super) items: &'t [Id],
    /// The token before the first item, and the one after the last.
    pub(super) open: u32,
    pub(super) close: u32,
    pub(super) area: Area,
    pub(super) tactic: Tactic,
    pub(super) trailing: Trailing,
    pub(super) keeps_blanks: bool,
    pub(super) aligns_comments: bool,
    pub(super) ends_line: bool,
}

/// The comments that belong to one item.
#[derive(Debug, Clone, Copy)]
pub(super) struct Notes<'a> {
    pub(super) before: &'a [Comment],
    pub(super) after: &'a [Comment],
    /// Whether a blank line follows.
    pub(super) blank: bool,
    pub(super) end: usize,
}

/// An item with a comment at the end of its line.
#[derive(Debug, Clone, Copy)]
pub(super) struct Beside {
    /// Where the item starts in the output.
    pub(super) from: usize,
    pub(super) width: usize,
    pub(super) comment: Comment,
    pub(super) is_first: bool,
    pub(super) is_last: bool,
}

impl<'a> Writer<'a> {
    pub(super) fn has_comments(&self, open: u32, close: u32) -> bool {
        self.token(close).comments != self.token(open).comments
    }

    /// Finds the comments of the item at `index`. `start` is the `end` of the notes before it.
    pub(super) fn notes(&self, list: &List, index: usize, start: usize) -> Notes<'a> {
        let node = self.tree_node(list.items[index]);
        let first = self.token(node.first).comments as usize;
        let inner = self.token(node.end - 1).comments as usize;
        let next = list
            .items
            .get(index + 1)
            .map(|&id| self.tree_node(id).first);
        let Some(next) = next else {
            let end = self.token(list.close).comments as usize;
            return Notes {
                before: &self.comments[start..first],
                after: &self.comments[inner..end],
                blank: false,
                end,
            };
        };
        let separator = self.token(node.end).comments as usize;
        let limit = self.token(next).comments as usize;
        let rest = &self.comments[separator..limit];
        let next_lines = self.token(next).lines;
        let is_joined = next_lines == 0 && rest.iter().all(|comment| comment.lines == 0);
        let count = rest.iter().take_while(|comment| comment.lines == 0).count();
        let end = if is_joined {
            separator
        } else {
            separator + count
        };
        let lines = self.comments[end..limit]
            .first()
            .map_or(next_lines, |comment| comment.lines);
        Notes {
            before: &self.comments[start..first],
            after: &self.comments[inner..end],
            blank: lines > 1,
            end,
        }
    }

    pub(super) fn list(&mut self, list: List) -> Written {
        if list.tactic == Tactic::Column {
            return self.column(list);
        }
        if list.tactic == Tactic::Fill && self.has_comments(list.open, list.close) {
            return self.fill(list);
        }
        let mut start = self.token(list.open).comments as usize;
        let trails = match list.trailing {
            Trailing::Always => true,
            Trailing::InColumn => list.tactic == Tactic::Fill && list.ends_line,
            Trailing::Never => false,
        };
        let count = list.items.len();
        let mut row = self.out.len();
        for (index, &id) in list.items.iter().enumerate() {
            let notes = self.notes(&list, index, start);
            start = notes.end;
            if index > 0 {
                let breaks = match list.tactic {
                    Tactic::Message(alone) => index == alone || index == alone + 1,
                    Tactic::Fill => {
                        let start = self.point();
                        self.inline_node(id, notes, list.area)?;
                        let separator = usize::from(index + 1 < count);
                        let width = self.columns(&self.out[start.at..]) + separator;
                        self.back(start);
                        self.columns(&self.out[row..]) + 1 + width > list.area.width
                    }
                    _ => false,
                };
                if breaks {
                    self.new_line(list.area.margin());
                    row = self.out.len();
                } else {
                    self.put(b" ");
                }
            }
            self.inline_node(id, notes, list.area)?;
            for &comment in notes.after {
                if !comment.is_block {
                    return Err(TooWide);
                }
                self.put(b" ");
                self.comment(comment, list.area.margin());
            }
            if index + 1 < count || trails {
                self.put(b",");
            }
        }
        Ok(())
    }

    /// Writes an item with the comments before it on the same line.
    fn inline_node(&mut self, id: Id, notes: Notes, area: Area) -> Written {
        for &comment in notes.before {
            if !comment.is_block {
                return Err(TooWide);
            }
            self.comment(comment, area.margin());
            self.put(b" ");
        }
        self.node(id, area)
    }

    /// Writes as many items on each line as fit, with comments between them.
    fn fill(&mut self, list: List) -> Written {
        let margin = list.area.margin();
        let mut start = self.token(list.open).comments as usize;
        let mut row = self.out.len();
        let mut group = None;
        let count = list.items.len();
        for (index, &id) in list.items.iter().enumerate() {
            let notes = self.notes(&list, index, start);
            start = notes.end;
            let node = self.tree_node(id);
            let has_comma = index + 1 < count || list.trailing != Trailing::Never;
            let width = self.columns(&self.out[row..]) + 1 + self.node_width(node);
            let is_apart = notes
                .before
                .first()
                .is_some_and(|comment| comment.lines > 0);
            if self.out.len() > row {
                if is_apart || width + usize::from(index + 1 < count) > list.area.width {
                    self.new_line(margin);
                    row = self.out.len();
                } else {
                    self.put(b" ");
                }
            }
            self.comments_above(notes.before, id, margin);
            if !notes.before.is_empty() {
                row = self.line_start() + margin;
            }
            let from = self.out.len();
            self.node(id, list.area)?;
            if has_comma {
                self.put(b",");
            }
            if notes.after.is_empty() {
                group = None;
                continue;
            }
            self.comments_beside(&list, index, notes, from, has_comma, &mut group);
            if index + 1 < count {
                self.new_line(margin);
                row = self.out.len();
            }
        }
        Ok(())
    }

    fn column(&mut self, list: List) -> Written {
        let margin = list.area.margin();
        let mut start = self.token(list.open).comments as usize;
        let mut group = None;
        let count = list.items.len();
        for (index, &id) in list.items.iter().enumerate() {
            let is_last = index + 1 == count;
            if index > 0 {
                self.new_line(margin);
            }
            let notes = self.notes(&list, index, start);
            start = notes.end;
            self.comments_above(notes.before, id, margin);
            let from = self.out.len();
            self.node(id, list.area)?;
            let node = self.tree_node(id);
            let is_kept = node.has(IN_MACRO) && self.token(node.end).kind != Kind::Comma;
            let has_comma = !is_last || list.trailing != Trailing::Never && !is_kept;
            if has_comma {
                self.put(b",");
            }
            if notes.after.is_empty() {
                group = None;
            } else {
                self.comments_beside(&list, index, notes, from, has_comma, &mut group);
            }
            if notes.blank && !is_last && list.keeps_blanks {
                self.blank_line();
                group = None;
            }
        }
        Ok(())
    }

    fn comments_above(&mut self, comments: &[Comment], id: Id, margin: usize) {
        for (index, &comment) in comments.iter().enumerate() {
            if index > 0 {
                if comment.lines > 1 {
                    self.blank_line();
                }
                if comment.lines > 0 {
                    self.new_line(margin)
                } else {
                    self.put(b" ")
                }
            }
            self.comment(comment, margin);
        }
        if let Some(last) = comments.last() {
            let next = self.token(self.tree_node(id).first);
            if last.is_block && next.lines == 0 {
                self.put(b" ");
            } else {
                self.new_line(margin);
            }
        }
    }

    /// Writes the comments after an item, in line with those of the items around it. `group`
    /// is the width of the widest item in the group.
    fn comments_beside(
        &mut self,
        list: &List,
        index: usize,
        notes: Notes,
        from: usize,
        has_comma: bool,
        group: &mut Option<usize>,
    ) {
        let margin = list.area.margin();
        let first = notes.after[0];
        let is_last = index + 1 == list.items.len();
        if first.lines > 0 {
            self.comments_in_lines(notes.after, margin, false);
            *group = None;
            return;
        }
        let padding = if list.aligns_comments {
            let beside = Beside {
                from,
                width: self.columns(&self.out[from..]) - usize::from(has_comma),
                comment: first,
                is_first: index == 0,
                is_last,
            };
            self.comment_padding(beside, group, |writer, overhead| {
                writer.widest_in_group(list, index, beside.width, overhead, notes)
            })
        } else {
            0
        };
        for _ in 0..padding {
            self.put(b" ");
        }
        if is_last && !has_comma && group.is_some() {
            self.put(b" ");
        }
        self.comments_in_lines(notes.after, margin, false);
        if notes.after.iter().any(|comment| comment.lines > 0) {
            *group = None;
        }
    }

    /// Returns the spaces that put a comment in line with those of its group.
    pub(super) fn comment_padding(
        &mut self,
        beside: Beside,
        group: &mut Option<usize>,
        widest: impl Fn(&mut Self, usize) -> usize,
    ) -> usize {
        if self.is_multiline(beside.from) {
            return 0;
        }
        let text = beside.comment.text(self.source);
        let text = &text[..memchr::memchr(b'\n', text).unwrap_or(text.len())];
        let text_width = self.columns(text);
        let mut find = |writer: &mut Self| {
            if group.is_none() && !beside.is_last {
                let line = if beside.is_first { beside.from } else { 0 };
                let overhead = writer.last_width(line) + text_width;
                *group = Some(widest(writer, overhead));
            }
            let padding = group.map_or(0, |widest| widest.saturating_sub(beside.width));
            let used = text_width + writer.last_width(0) + padding + 1;
            if used <= writer.max_width() {
                return Some(padding);
            }
            *group = None;
            None
        };
        find(self).or_else(|| find(self)).unwrap_or(0)
    }

    fn widest_in_group(
        &mut self,
        list: &List,
        index: usize,
        width: usize,
        overhead: usize,
        notes: Notes,
    ) -> usize {
        let mut widest = width;
        let Notes {
            end: mut start,
            mut blank,
            ..
        } = notes;
        for next in index + 1..list.items.len() {
            if blank && list.keeps_blanks {
                break;
            }
            let notes = self.notes(list, next, start);
            start = notes.end;
            let is_beside = notes
                .after
                .first()
                .is_some_and(|comment| comment.lines == 0)
                && notes.after.iter().skip(1).all(|comment| comment.lines == 0);
            if !notes.before.is_empty() || !is_beside {
                break;
            }
            let point = self.point();
            let is_written = self.node(list.items[next], list.area).is_ok();
            let is_multiline = self.is_multiline(point.at);
            let width = self.columns(&self.out[point.at..]);
            self.back(point);
            if !is_written || is_multiline || width + overhead > self.max_width() {
                break;
            }
            widest = widest.max(width);
            blank = notes.blank;
        }
        widest
    }
}
