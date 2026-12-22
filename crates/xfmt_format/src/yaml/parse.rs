use super::{
    MAX_DEPTH,
    event::{Event, Kind},
    reader::{Stop, fail, is_blank, line_end, plain, quoted, skip_spaces, word_end},
    value::has_template,
};
use crate::{TEMPLATE, Unformattable};

#[derive(Debug, Clone, Copy)]
pub(super) struct Collection {
    pub(super) column: usize,
    is_sequence: bool,
}

/// The value that a key or dash still waits for.
#[derive(Debug, Clone, Copy)]
pub(super) struct Slot {
    /// How many events there were when its line ended.
    pub(super) events: usize,
}

/// Buffers for the parser.
#[derive(Debug, Default)]
pub(super) struct Buffers {
    stack: Vec<Collection>,
    closed: Vec<Collection>,
}

/// Reads YAML into events. It refuses what it does not know for certain.
pub(super) struct Parser<'a> {
    pub(super) source: &'a [u8],
    pub(super) events: &'a mut Vec<Event>,
    pub(super) stack: &'a mut Vec<Collection>,
    closed: &'a mut Vec<Collection>,
    pub(super) slot: Option<Slot>,
    /// Whether the document has its value, or part of it.
    pub(super) has_root: bool,
    /// The first comment that is not known to belong to something yet.
    first_loose: usize,
    line: usize,
    has_blank: bool,
    pub(super) has_template: bool,
    /// The first value that YAML itself wants deeper, though many parsers accept it.
    pub(super) shallow: Option<usize>,
}

impl<'a> Parser<'a> {
    pub(super) fn new(
        source: &'a [u8],
        events: &'a mut Vec<Event>,
        buffers: &'a mut Buffers,
    ) -> Self {
        events.clear();
        buffers.stack.clear();
        Self {
            source,
            events,
            stack: &mut buffers.stack,
            closed: &mut buffers.closed,
            slot: None,
            has_root: false,
            first_loose: 0,
            line: 0,
            has_blank: false,
            has_template: has_template(source),
            shallow: None,
        }
    }

    /// Returns where a value starts that has a line which is not deeper than its parent.
    pub(super) fn parse(mut self) -> Result<Option<usize>, Unformattable> {
        let mut at = 0;
        while at < self.source.len() {
            self.line = at;
            let mut start = at;
            while self.source.get(start) == Some(&b' ') {
                start += 1;
            }
            match self.source.get(start) {
                None | Some(b'\n') => {
                    self.has_blank = true;
                    at = start + 1;
                    continue;
                }
                Some(b'\t') => {
                    let text = skip_spaces(self.source, start);
                    if !is_blank(self.source.get(text)) {
                        return self.refuse(start, "a tab is used as indentation");
                    }
                    self.has_blank = true;
                    at = text + 1;
                    continue;
                }
                Some(b'#') => {
                    at = self.comment(start, Kind::Comment) + 1;
                    continue;
                }
                _ => {}
            }
            let end = match self.marker(start)? {
                Some(end) => end,
                None => self.line(start)?,
            };
            at = self.finish_line(end)? + 1;
            if let Some(slot) = &mut self.slot {
                slot.events = self.events.len();
            }
        }
        self.settle_end();
        Ok(self.shallow)
    }

    pub(super) fn emit(&mut self, kind: Kind, start: usize, end: usize) {
        self.events.push(Event {
            kind,
            opens: false,
            has_blank: std::mem::take(&mut self.has_blank) && !self.events.is_empty(),
            depth: self.stack.len() as u32,
            start: start as u32,
            end: end as u32,
            column: 0,
        });
    }

    fn comment(&mut self, start: usize, kind: Kind) -> usize {
        let end = line_end(self.source, start);
        let text = self.source[start..end].trim_ascii_end();
        self.emit(kind, start, start + text.len());
        if let Some(event) = self.events.last_mut() {
            event.column = (start - self.line) as u32;
        }
        end
    }

    /// Reads the comment that ends a line. Returns where the line break is.
    fn finish_line(&mut self, at: usize) -> Result<usize, Unformattable> {
        let start = skip_spaces(self.source, at);
        let end = match self.source.get(start) {
            None | Some(b'\n') => start,
            Some(b'#') if start > at => self.comment(start, Kind::Trailing),
            _ => return self.refuse(start, "something follows a finished value"),
        };
        self.first_loose = self.events.len();
        Ok(end)
    }

    pub(super) fn refuse<T>(&self, at: usize, reason: &'static str) -> Result<T, Unformattable> {
        fail(at, if self.has_template { TEMPLATE } else { reason })
    }

    /// Reads `---`, `...` or a directive.
    fn marker(&mut self, start: usize) -> Result<Option<usize>, Unformattable> {
        if start != self.line {
            return Ok(None);
        }
        let rest = &self.source[start..];
        if rest[0] == b'%' {
            if self.has_root {
                return self.refuse(start, "a directive is inside a document");
            }
            let end = line_end(self.source, start);
            let text = self.source[start..end].trim_ascii_end().len();
            self.settle_end();
            self.emit(Kind::Directive, start, start + text);
            return Ok(Some(end));
        }
        let kind = match rest {
            [b'-', b'-', b'-', ..] => Kind::Start,
            [b'.', b'.', b'.', ..] => Kind::Finish,
            _ => return Ok(None),
        };
        if !is_blank(rest.get(3)) {
            return Ok(None);
        }
        let next = skip_spaces(self.source, start + 3);
        if !matches!(self.source.get(next), None | Some(b'\n' | b'#')) {
            return self.refuse(next, "a value is on the same line as `---`");
        }
        self.settle_end();
        self.stack.clear();
        self.slot = None;
        self.has_root = false;
        self.emit(kind, start, start + 3);
        if kind == Kind::Start {
            self.slot = Some(Slot { events: 0 });
        }
        Ok(Some(start + 3))
    }

    /// Reads a line that starts a key, an item or a value.
    fn line(&mut self, start: usize) -> Result<usize, Unformattable> {
        let column = start - self.line;
        let is_dash = self.is_dash(start);
        self.closed.clear();
        self.closed.extend_from_slice(self.stack);
        let mut is_next_item = false;
        while let Some(&top) = self.stack.last() {
            if top.column < column {
                break;
            }
            if top.column == column {
                if top.is_sequence == is_dash {
                    is_next_item = true;
                    self.slot = None;
                    break;
                }
                if is_dash && self.slot.is_some() {
                    break;
                }
            }
            self.stack.pop();
            self.slot = None;
        }
        if self.events.last().map(|event| event.kind) == Some(Kind::Directive) {
            return self.refuse(start, "a directive is not followed by `---`");
        }
        if !is_next_item && !self.stack.is_empty() && self.slot.is_none() {
            return self.refuse(start, "the indentation matches nothing above this line");
        }
        if !is_next_item && self.stack.is_empty() && self.has_root {
            return self.refuse(start, "a document has more than one value");
        }
        self.settle(column, self.stack.len() - usize::from(is_next_item));
        self.item(start, is_next_item)
    }

    fn is_dash(&self, at: usize) -> bool {
        self.source[at] == b'-' && is_blank(self.source.get(at + 1))
    }

    /// Finds the depth of the comments since the last line, now that the next one is known.
    fn settle(&mut self, next_column: usize, next_depth: usize) {
        if let Some(slot) = self.slot {
            match self.events.get_mut(slot.events) {
                Some(event) => event.has_blank = false,
                None => self.has_blank = false,
            }
        }
        let (before, loose) = self.events.split_at_mut(self.first_loose);
        let is_after_block = before.last().is_some_and(|event| event.kind == Kind::Block);
        let deepest = self
            .closed
            .len()
            .saturating_sub(usize::from(is_after_block));
        for event in loose {
            let column = event.column as usize;
            event.depth = if column <= next_column {
                next_depth
            } else {
                comment_depth(self.closed, column, next_column)
                    .min(deepest)
                    .max(next_depth)
            } as u32;
        }
        self.first_loose = self.events.len();
    }

    /// Settles the comments that end a document.
    fn settle_end(&mut self) {
        self.closed.clear();
        self.closed.extend_from_slice(self.stack);
        self.slot = None;
        self.settle(0, 0);
    }

    /// Reads dashes and keys, and what follows them on their line.
    fn item(&mut self, start: usize, is_next_item: bool) -> Result<usize, Unformattable> {
        let mut at = start;
        let mut is_next_item = is_next_item;
        while self.is_dash(at) {
            self.collect(at, at + 1, Kind::Dash, is_next_item)?;
            is_next_item = false;
            let next = skip_spaces(self.source, at + 1);
            if matches!(self.source.get(next), None | Some(b'\n' | b'#')) {
                return Ok(at + 1);
            }
            if self.source[at + 1..next].contains(&b'\t') {
                return self.refuse(at + 1, "a tab follows `-`");
            }
            at = next;
        }
        let first = at;
        while matches!(self.source.get(at), Some(b'&' | b'!')) {
            let end = word_end(self.source, at);
            let next = skip_spaces(self.source, end);
            if matches!(self.source.get(next), None | Some(b'\n' | b'#')) {
                if is_next_item {
                    return self.refuse(first, "a key is missing");
                }
                return self.properties(first);
            }
            at = next;
        }
        let Some(end) = self.key(at)? else {
            if is_next_item {
                return self.refuse(at, "a key is missing its `:`");
            }
            return self.value(first);
        };
        self.collect(first, end, Kind::Key, is_next_item)?;
        let colon = skip_spaces(self.source, end);
        let next = skip_spaces(self.source, colon + 1);
        if matches!(self.source.get(next), None | Some(b'\n' | b'#')) {
            return Ok(colon + 1);
        }
        self.value(next)
    }

    /// Adds a key or a dash, and opens its collection if it is the first.
    fn collect(
        &mut self,
        start: usize,
        end: usize,
        kind: Kind,
        is_next_item: bool,
    ) -> Result<(), Unformattable> {
        if !is_next_item {
            if self.stack.len() >= MAX_DEPTH {
                return fail(start, "collections are nested more than 128 deep");
            }
            self.stack.push(Collection {
                column: start - self.line,
                is_sequence: kind == Kind::Dash,
            });
        }
        self.has_root = true;
        self.emit(kind, start, end);
        if let Some(event) = self.events.last_mut() {
            event.opens = !is_next_item;
            event.depth -= 1;
        }
        self.slot = Some(Slot { events: 0 });
        Ok(())
    }

    /// Finds the end of a key, or returns `None` if a value starts here.
    fn key(&self, at: usize) -> Result<Option<usize>, Unformattable> {
        let end = match self.source[at] {
            b'"' | b'\'' => {
                let end = quoted(self.source, at)
                    .or_else(|problem| self.refuse(problem.offset, problem.reason))?;
                if end > line_end(self.source, at) {
                    return Ok(None);
                }
                end
            }
            b'*' => word_end(self.source, at),
            b'|' | b'>' | b'[' | b'{' => return Ok(None),
            b'?' if is_blank(self.source.get(at + 1)) => {
                return self.refuse(at, "a key is written with `?`");
            }
            _ => {
                let (end, _, stop) = plain(self.source, at);
                if stop == Stop::Colon {
                    self.check_plain(at, end)?;
                    return Ok(Some(end));
                }
                return Ok(None);
            }
        };
        let colon = skip_spaces(self.source, end);
        let is_key = self.source.get(colon) == Some(&b':') && is_blank(self.source.get(colon + 1));
        Ok(is_key.then_some(end))
    }
}

/// Finds which collection a comment belongs to, if it is indented more than what follows it.
fn comment_depth(closed: &[Collection], column: usize, next_column: usize) -> usize {
    let is_inside = |collection: &Collection| collection.column <= column;
    let Some(depth) = closed.iter().rposition(is_inside) else {
        return 0;
    };
    if depth + 1 == closed.len() && closed[depth].column < column {
        return depth + 1;
    }
    if closed[depth].column > next_column {
        return depth;
    }
    let mut deeper = closed.iter();
    deeper
        .position(|collection| collection.column > next_column)
        .unwrap_or(depth)
}
