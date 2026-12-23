//! Bracketed lists: arguments, arrays, tuples and generic arguments.

use super::{
    area::{Area, TooWide, Written},
    list::{List, Tactic, Trailing},
    token::Kind,
    tree::{Id, Shape},
    writer::Writer,
};

/// The widest item that shares its line with others when a list is too long for one line.
const SHORT_ITEM: usize = 10;

#[derive(Debug, Clone, Copy)]
pub(super) struct Bracketed<'t> {
    pub(super) items: &'t [Id],
    /// The brackets. The text of `open` and `close` is written as it is.
    pub(super) open: u32,
    pub(super) close: u32,
    /// Where the text before the bracket starts in the output.
    pub(super) from: usize,
    /// The widest list that stays on one line when it has several items.
    pub(super) limit: usize,
    pub(super) trailing: Trailing,
    /// How many arguments come before the message of a macro such as `assert!`.
    pub(super) message: Option<usize>,
    pub(super) is_code: bool,
    /// Brackets to write in place of those in the source.
    pub(super) brackets: Option<(&'t [u8], &'t [u8])>,
}

/// The areas that the items of a list can take.
#[derive(Clone, Copy)]
struct Room {
    /// Columns for the whole list on the line of the bracket.
    row: usize,
    beside: Area,
    nested: Area,
    /// Where the closing bracket goes when it has a line of its own.
    indent: usize,
}

impl Writer<'_> {
    pub(super) fn bracketed(&mut self, list: Bracketed, area: Area) -> Written {
        let used = self.advance(list.from, area);
        let has_notes = self.has_notes(list);
        let Some(&last) = list.items.last() else {
            return self.empty_list(list, area, used, has_notes);
        };
        let beside = area
            .after(self.last_width(list.from) + 1)
            .and_then(|area| area.before(1));
        let room = Room {
            row: area.width.saturating_sub(used + 2),
            beside: beside.unwrap_or(Area { width: 0, ..area }),
            nested: area.block().nested().before(1)?,
            indent: area.indent,
        };
        self.put(list.brackets.map_or(self.text(list.open), |(open, _)| open));
        let content = self.point();
        let has_line_comments = has_notes && self.has_line_notes(list);
        let name = content.at - list.from - 1;
        let combines = list.is_code
            && list.items.len() == 1
            && !self.has_attributes(last)
            && name < self.step();
        let overflows = combines || self.can_overflow_list(list, last);
        if !has_line_comments && overflows {
            let written = self.overflowing(list, room, last, combines, has_notes)?;
            if written {
                self.close_bracket(list);
                return Ok(());
            }
            self.back(content);
        }
        if has_line_comments {
            return self.in_lines(list, room);
        }
        if list.items.len() == 1 && room.row != 0 && !has_notes {
            self.node(last, room.nested)?;
            let width = self.columns(&self.out[content.at..]);
            if !self.is_multiline(content.at) && width <= room.row {
                self.trailing_comma(list.trailing == Trailing::Always);
                self.close_bracket(list);
                return Ok(());
            }
            self.back(content);
            return self.in_lines(list, room);
        }
        if self.fits_in_row(list, room) {
            let row = self.row_of(list, room.nested, Tactic::Row);
            self.list(row)?;
            self.close_bracket(list);
            return Ok(());
        }
        self.in_lines(list, room)
    }

    /// Writes brackets without items, the closing one on its own line when it does not fit.
    fn empty_list(&mut self, list: Bracketed, area: Area, used: usize, has_notes: bool) -> Written {
        if has_notes {
            return Err(TooWide);
        }
        self.put(list.brackets.map_or(self.text(list.open), |(open, _)| open));
        if list.is_code && used + 2 > area.width {
            self.new_line(area.indent);
        }
        self.close_bracket(list);
        Ok(())
    }

    fn close_bracket(&mut self, list: Bracketed) {
        self.put(
            list.brackets
                .map_or(self.text(list.close), |(_, close)| close),
        );
    }

    fn trailing_comma(&mut self, is_wanted: bool) {
        if is_wanted {
            self.put(b",");
        }
    }

    /// Whether there are comments between the brackets that are not inside an item.
    fn has_notes(&self, list: Bracketed) -> bool {
        let all = self.token(list.close).comments - self.token(list.open).comments;
        if all == 0 {
            return false;
        }
        let nodes = list.items.iter().map(|&id| self.tree_node(id));
        let inner: u32 = nodes
            .map(|node| self.comments_within(node.first, node.end))
            .sum();
        inner != all
    }

    fn has_line_notes(&self, list: Bracketed) -> bool {
        let mut from = self.token(list.open).comments as usize;
        let mut has_line = false;
        for &id in list.items {
            let node = self.tree_node(id);
            let end = self.token(node.first).comments as usize;
            has_line |= self.comments[from..end]
                .iter()
                .any(|comment| !comment.is_block);
            from = self.token(node.end - 1).comments as usize;
        }
        let end = self.token(list.close).comments as usize;
        has_line
            || self.comments[from..end]
                .iter()
                .any(|comment| !comment.is_block)
    }

    fn can_overflow_list(&self, list: Bracketed, last: Id) -> bool {
        if list.is_code {
            return self.can_overflow(last, list.items.len());
        }
        if list.items.len() != 1 || self.has_attributes(last) {
            return false;
        }
        let last = self.peeled(last);
        matches!(self.tree_node(last).shape, Shape::Tuple) || self.is_overflowing_pattern(last)
    }

    /// Writes the list with its last item starting on the line of the bracket. Returns whether
    /// that is how it should look.
    fn overflowing(
        &mut self,
        list: Bracketed,
        room: Room,
        last: Id,
        combines: bool,
        has_notes: bool,
    ) -> Written<bool> {
        let content = self.out.len();
        let (_, others) = list.items.split_last().ok_or(TooWide)?;
        let limit = room.row.min(list.limit);
        if has_notes || !others.is_empty() {
            let list = self.row_of(list, room.nested, Tactic::Row);
            let mut start = self.token(list.open).comments as usize;
            for index in 0..list.items.len() {
                let notes = self.notes(&list, index, start);
                start = notes.end;
                for &comment in notes.before {
                    self.comment(comment, 0);
                    self.put(b" ");
                }
                if index < others.len() {
                    let id = list.items[index];
                    if self.width(self.tree_node(id).first, self.tree_node(id).end) > limit + 8
                        || self.node(id, list.area).is_err()
                    {
                        return Ok(false);
                    }
                    self.put(b",");
                }
                for &comment in notes.after {
                    if index == others.len() {
                        return Ok(false);
                    }
                    self.put(b" ");
                    self.comment(comment, 0);
                }
                if index < others.len() {
                    self.put(b" ");
                }
                if self.is_multiline(content) || self.out.len() - content > limit * 4 {
                    return Ok(false);
                }
            }
        }
        let used = self.columns(&self.out[content..]);
        let area = if others.is_empty() && !self.is_nested_call(last) {
            Ok(room.beside)
        } else {
            Area {
                width: room.beside.width.min(list.limit),
                ..room.beside
            }
            .after(used)
        };
        let Ok(area) = area else { return Ok(false) };
        let start = self.point();
        let keeps_line = !combines && self.is_method_call(last);
        let outer = self.one_line_chain;
        self.one_line_chain |= keeps_line;
        let written = self.last_item(list.items, last, area);
        self.one_line_chain = outer;
        if written.is_err() || self.first_width(content) > limit {
            return Ok(false);
        }
        if others.is_empty() && self.breaks(start.at) == 1 {
            let overflowed = self.cut(start);
            let is_written = self.node(last, room.nested).is_ok();
            if is_written && !self.is_multiline(start.at) {
                if self.columns(&self.out[start.at..]) > room.row {
                    let line = self.cut(start);
                    self.new_line(room.nested.margin());
                    self.paste(&line);
                    self.new_line(room.indent);
                }
            } else {
                self.back(start);
                self.paste(&overflowed);
            }
        }
        self.trailing_comma(list.trailing == Trailing::Always);
        Ok(true)
    }

    fn last_item(&mut self, items: &[Id], last: Id, area: Area) -> Written {
        match self.tree_node(last).shape {
            Shape::Closure => {
                let is_closure = |&&id: &&Id| self.tree_node(id).shape == Shape::Closure;
                if items.iter().filter(is_closure).count() > 1 {
                    return Err(TooWide);
                }
                self.last_closure(last, area)
            }
            Shape::If | Shape::While | Shape::For | Shape::Loop | Shape::Match => {
                if self.condition_breaks(last, area) {
                    return Err(TooWide);
                }
                self.node(last, area)
            }
            _ => self.node(last, area),
        }
    }

    fn row_of<'t>(&self, list: Bracketed<'t>, area: Area, tactic: Tactic) -> List<'t> {
        List {
            items: list.items,
            open: list.open,
            close: list.close,
            area,
            tactic,
            trailing: list.trailing,
            keeps_blanks: false,
            aligns_comments: true,
            ends_line: true,
        }
    }

    fn fits_in_row(&mut self, list: Bracketed, room: Room) -> bool {
        let limit = room.row.min(list.limit);
        let row = self.row_of(list, room.nested, Tactic::Row);
        let row = List {
            trailing: Trailing::Never,
            ..row
        };
        self.row_width(row, limit).is_some()
    }

    /// Returns the width of the list on one line, or `None` if that is more than `limit`.
    pub(super) fn row_width(&mut self, list: List, limit: usize) -> Option<usize> {
        let (Some(&first), Some(&last)) = (list.items.first(), list.items.last()) else {
            return Some(0);
        };
        let (first, last) = (self.tree_node(first), self.tree_node(last));
        if self.width(first.first, last.end) > limit + 8 + 2 * list.items.len() {
            return None;
        }
        let start = self.point();
        let is_written = self.list(list).is_ok();
        let width = self.columns(&self.out[start.at..]);
        let fits = is_written && !self.is_multiline(start.at) && width <= limit;
        self.back(start);
        fits.then_some(width)
    }

    /// Whether these items of a list fit on one line.
    fn fits_beside(&mut self, list: List, from: usize, to: usize, width: usize) -> bool {
        let items = &list.items[from..to];
        let (Some(&first), Some(&last)) = (items.first(), items.last()) else {
            return true;
        };
        let part = List {
            items,
            open: self.tree_node(first).first,
            close: self.tree_node(last).end - 1,
            trailing: Trailing::Never,
            tactic: Tactic::Row,
            ..list
        };
        self.row_width(part, width).is_some()
    }

    /// Writes the list on lines of its own.
    fn in_lines(&mut self, list: Bracketed, room: Room) -> Written {
        let is_simple = list.is_code && self.is_every_simple(list.items);
        if is_simple && let Some(before) = list.message.filter(|&count| count < list.items.len()) {
            let start = self.point();
            self.new_line(room.nested.margin());
            let row = self.row_of(list, room.nested, Tactic::Message(before));
            self.list(List {
                trailing: Trailing::Never,
                ..row
            })?;
            let width = room.nested.width;
            let fits = self.fits_beside(row, 0, before, width)
                && self.fits_beside(row, before + 1, list.items.len(), width);
            if fits {
                self.trailing_comma(list.trailing == Trailing::Always);
                self.new_line(room.indent);
                self.close_bracket(list);
                return Ok(());
            }
            self.back(start);
        }
        let is_short = |&id: &Id| self.node_width(self.tree_node(id)) <= SHORT_ITEM;
        let is_free = list.message.is_none_or(|count| count >= list.items.len());
        let fills = is_free && is_simple && list.items.iter().all(is_short);
        if fills {
            self.new_line(room.nested.margin());
            self.list(self.row_of(list, room.nested, Tactic::Fill))?;
            self.new_line(room.indent);
            self.close_bracket(list);
            return Ok(());
        }
        self.in_column(list, room)
    }

    fn in_column(&mut self, list: Bracketed, room: Room) -> Written {
        self.new_line(room.nested.margin());
        self.list(self.row_of(list, room.nested, Tactic::Column))?;
        self.new_line(room.indent);
        self.close_bracket(list);
        Ok(())
    }

    /// Returns what happens to a comma after the last item. In a macro it stays as it is.
    pub(super) fn trailing(&self, id: Id) -> Trailing {
        let node = self.tree_node(id);
        if !node.has(super::tree::IN_MACRO) {
            Trailing::InColumn
        } else if node.has(super::tree::TRAILING) {
            Trailing::Always
        } else {
            Trailing::Never
        }
    }

    /// Returns how many arguments of the macro come before its message.
    pub(super) fn message_index(&self, node: super::tree::Node) -> Option<usize> {
        if node.op - node.head != 2 || self.token(node.op).kind == Kind::OpenBrace {
            return None;
        }
        match self.text(node.head) {
            b"eprint" | b"eprintln" | b"format" | b"format_args" | b"print" | b"println"
            | b"panic" | b"unreachable" | b"debug" | b"error" | b"info" | b"trace" | b"warn" => {
                Some(0)
            }
            b"assert" | b"debug_assert" | b"write" | b"writeln" => Some(1),
            b"assert_eq" | b"assert_ne" | b"debug_assert_eq" | b"debug_assert_ne" => Some(2),
            _ => None,
        }
    }
}
