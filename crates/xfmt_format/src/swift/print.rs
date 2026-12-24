use memchr::memrchr;
use xfmt_layout::{display_width, write_spaces};

use super::{
    item::{BreakKind, Comment, Indent, Indents, Item, Newlines},
    measure::{Buffers, measure},
    stream::Items,
    token::PieceKind,
};
use crate::Widths;

const MOST_NEWLINES: u32 = 2;

struct OpenBreak {
    kind: Indents,
    line: u32,
    is_continued: bool,
    is_block: bool,
}

impl OpenBreak {
    fn units(&self) -> usize {
        usize::from(self.is_continued) + usize::from(self.is_block)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Behavior {
    Unset,
    Continues,
    Stays,
}

#[derive(Clone, Copy)]
struct Context {
    line: u32,
    behavior: Behavior,
}

/// Lays out items the way swift-format's pretty printer does.
pub(super) struct Printer<'a> {
    source: &'a str,
    items: &'a Items,
    widths: Widths,
    out: &'a mut Vec<u8>,
    is_line_start: bool,
    newlines: u32,
    line: u32,
    spaces: usize,
    column: usize,
    units: usize,
    is_continuation: bool,
    was_break: bool,
    groups: Vec<bool>,
    open: Vec<OpenBreak>,
    contexts: Vec<Context>,
    ended: Option<Context>,
    continuations: Vec<bool>,
    lists: Vec<u32>,
    suppressed: u32,
    allows_source: bool,
    follows_comment: bool,
}

pub(super) fn print(
    source: &str,
    items: &Items,
    widths: Widths,
    buffers: &mut Buffers,
    out: &mut Vec<u8>,
) {
    measure(source, items, widths.line as i64, buffers);
    out.clear();
    let mut printer = Printer {
        source,
        items,
        widths,
        out,
        is_line_start: true,
        newlines: 0,
        line: 1,
        spaces: 0,
        column: 0,
        units: 0,
        is_continuation: false,
        was_break: false,
        groups: Vec::new(),
        open: Vec::new(),
        contexts: Vec::new(),
        ended: None,
        continuations: Vec::new(),
        lists: Vec::new(),
        suppressed: 0,
        allows_source: false,
        follows_comment: false,
    };
    for (item, length) in items.list.iter().zip(&buffers.lengths) {
        printer.item(*item, *length);
    }
}

impl Printer<'_> {
    fn fits(&self, length: i64) -> bool {
        self.is_line_start || length <= self.widths.line as i64 - self.column as i64
    }

    /// The line that a bracket is on, counting the start of a line as the line before it.
    fn bracket_line(&self) -> u32 {
        self.line - u32::from(self.is_line_start)
    }

    fn indent(&self) -> usize {
        (self.units + usize::from(self.is_continuation)) * self.widths.indent
    }

    fn write(&mut self, text: &[u8]) {
        if self.is_line_start {
            self.column = self.indent();
            write_spaces(self.out, self.column);
            self.is_line_start = false;
        } else {
            write_spaces(self.out, self.spaces);
        }
        self.out.extend_from_slice(text);
        self.newlines = 0;
        self.spaces = 0;
        self.advance(text);
    }

    fn advance(&mut self, text: &[u8]) {
        if let Some(last) = memrchr(b'\n', text) {
            self.line += text.iter().filter(|byte| **byte == b'\n').count() as u32;
            self.column = display_width(&text[last + 1..]);
        } else {
            self.column += display_width(text);
        }
    }

    fn write_newlines(&mut self, newlines: Newlines) {
        let count = match newlines {
            Newlines::Elective { .. } => u32::from(self.newlines == 0),
            Newlines::Soft { count, .. } => count.min(MOST_NEWLINES).saturating_sub(self.newlines),
            Newlines::Hard(count) => count,
        };
        if count == 0 {
            return;
        }
        for _ in 0..count {
            self.out.push(b'\n');
        }
        self.line += count;
        self.is_line_start = true;
        self.newlines += count;
        self.spaces = 0;
        self.column = 0;
    }

    fn item(&mut self, item: Item, length: i64) {
        match item {
            Item::ContextStart => {
                self.contexts.push(Context {
                    line: self.line,
                    behavior: Behavior::Unset,
                });
                self.ended = None;
            }
            Item::ContextEnd => {
                let closed = self.contexts.pop();
                self.ended = closed.filter(|_| !self.contexts.is_empty());
            }
            Item::Open { is_consistent } => {
                let breaks = is_consistent && (!self.fits(length) || self.was_break);
                self.groups.push(breaks);
            }
            Item::Close => {
                self.groups.pop();
            }
            Item::Break {
                kind,
                size,
                newlines,
            } => self.line_break(kind, size, newlines, length),
            Item::Space { size, .. } => self.enqueue(size),
            Item::Syntax { start, end } => {
                self.was_break = false;
                let source = self.source;
                self.write(&source.as_bytes()[start as usize..end as usize]);
            }
            Item::Comment { index, .. } => {
                self.was_break = false;
                let items = self.items;
                let comment = &items.comments[index as usize];
                self.follows_comment = matches!(comment.kind, PieceKind::Line | PieceKind::DocLine);
                self.comment(comment);
            }
            Item::Verbatim { index } => {
                let place = self.items.verbatims[index as usize];
                let source = self.source;
                write_spaces(self.out, self.indent());
                self.out.extend_from_slice(
                    &source.as_bytes()[place.start as usize..place.end as usize],
                );
                self.newlines = 0;
                self.spaces = 0;
                self.column += length as usize;
                self.was_break = false;
            }
            Item::DisableBreaking { allows_source } => {
                self.suppressed += 1;
                if self.suppressed == 1 || self.allows_source {
                    self.allows_source = allows_source;
                }
            }
            Item::EnableBreaking => self.suppressed = self.suppressed.saturating_sub(1),
            Item::ListStart => self.lists.push(self.bracket_line()),
            Item::ListEnd {
                is_collection,
                has_comma,
                is_single,
            } => {
                let start = self.lists.pop();
                let is_broken = start != Some(self.bracket_line());
                let writes = if is_collection {
                    is_broken && !is_single
                } else {
                    has_comma
                };
                if writes {
                    self.write(b",");
                }
            }
        }
    }

    fn enqueue(&mut self, size: u8) {
        self.spaces += usize::from(size);
        self.column += usize::from(size);
    }

    fn line_break(&mut self, kind: BreakKind, size: u8, newlines: Newlines, length: i64) {
        let mut must_break = self.groups.last().copied().unwrap_or_default();
        let mut continues = false;
        match kind {
            BreakKind::Open(indents) => self.open_break(indents, length, must_break),
            BreakKind::Close { must_break: needed } => {
                (must_break, continues) = self.close_break(needed, must_break);
            }
            BreakKind::Continue => continues = true,
            BreakKind::Same => {}
            BreakKind::Reset => must_break = self.is_continuation,
            BreakKind::Contextual => continues = self.contextual_break(length, must_break),
        }
        let mut overrides = false;
        match newlines {
            Newlines::Elective { .. } => {}
            Newlines::Soft { is_from_source, .. } => {
                overrides = self.follows_comment || (is_from_source && self.allows_source);
                must_break = true;
            }
            Newlines::Hard(_) => {
                overrides = true;
                must_break = true;
            }
        }
        let is_suppressed = self.suppressed > 0 && !overrides;
        if !is_suppressed && (must_break || !self.fits(length)) {
            self.is_continuation = continues;
            self.write_newlines(newlines);
            self.was_break = true;
        } else {
            if self.is_line_start {
                self.is_continuation = continues;
            }
            self.enqueue(size);
            self.was_break = false;
        }
        self.follows_comment = false;
    }

    fn open_break(&mut self, kind: Indents, length: i64, must_break: bool) {
        let line = self.bracket_line();
        let is_block = kind == Indents::Block;
        if is_block
            && let Some(last) = self.open.last_mut()
            && last.line == line
            && last.is_block
        {
            last.is_block = false;
            self.units -= 1;
        }
        let will_break = !is_block && (self.is_line_start || !self.fits(length) || must_break);
        let next = OpenBreak {
            kind,
            line,
            is_continued: self.is_continuation || will_break,
            is_block,
        };
        self.units += next.units();
        self.open.push(next);
        self.continuations.push(self.is_continuation);
        self.is_continuation = false;
    }

    fn close_break(&mut self, needed: bool, must_break: bool) -> (bool, bool) {
        let Some(open) = self.open.pop() else {
            return (must_break, false);
        };
        self.units -= open.units();
        let is_other_line = self.bracket_line() != open.line;
        if open.is_block
            && open.line == self.line
            && let Some(last) = self.open.last_mut()
            && last.kind == Indents::Block
            && !last.is_block
        {
            last.is_block = true;
            self.units += 1;
        }
        let mut must_break = must_break;
        if needed {
            must_break = is_other_line;
        } else if !self.fits(1) {
            must_break = true;
        } else {
            self.is_continuation = (open.is_continued || open.is_block) && is_other_line;
        }
        let was_continued = self.continuations.pop().unwrap_or_default()
            || open.is_continued
            || (open.kind == Indents::Continuation && is_other_line);
        self.is_continuation |= was_continued;
        (must_break, was_continued)
    }

    fn contextual_break(&mut self, length: i64, must_break: bool) -> bool {
        let will_break = must_break || !self.fits(length);
        let line = self.line;
        let ended = self.ended.take();
        let Some(active) = self.contexts.last_mut() else {
            return false;
        };
        if will_break
            && active.behavior == Behavior::Unset
            && let Some(closed) = ended
        {
            active.behavior = if closed.line == line {
                Behavior::Continues
            } else {
                Behavior::Stays
            };
        }
        active.behavior != Behavior::Stays || self.is_continuation
    }

    fn comment(&mut self, comment: &Comment) {
        let source = self.source;
        let parts = comment.parts.start as usize..comment.parts.end as usize;
        let mut parts = self.items.comment_parts[parts]
            .iter()
            .map(|(start, end)| &source[*start as usize..*end as usize]);
        let indent = self.indent();
        if matches!(comment.kind, PieceKind::Line | PieceKind::DocLine) {
            for (index, part) in parts.enumerate() {
                if index > 0 {
                    self.start_comment_line(indent);
                }
                self.write(part.trim_end().as_bytes());
            }
            return;
        }
        let Some(text) = parts.next() else {
            return;
        };
        let mut lines = text.split('\n').peekable();
        let first = lines.next().unwrap_or_default();
        let is_only = lines.peek().is_none();
        self.write(if is_only { first } else { first.trim_end() }.as_bytes());
        let moved = comment.indent.filter(|indent| {
            text.split('\n')
                .skip(1)
                .all(|line| can_strip(*indent, line))
        });
        while let Some(line) = lines.next() {
            let line = if lines.peek().is_some() {
                line.trim_end()
            } else {
                line
            };
            self.out.push(b'\n');
            self.line += 1;
            self.column = 0;
            if line.is_empty() {
                continue;
            }
            let line = match moved {
                Some(old) => {
                    write_spaces(self.out, indent);
                    self.column = indent;
                    old.strip(line).unwrap_or(line)
                }
                None => line,
            };
            self.out.extend_from_slice(line.as_bytes());
            self.column += display_width(line.as_bytes());
        }
    }

    fn start_comment_line(&mut self, indent: usize) {
        self.out.push(b'\n');
        write_spaces(self.out, indent);
        self.line += 1;
        self.column = indent;
    }
}

fn can_strip(indent: Indent, line: &str) -> bool {
    line.trim_end().is_empty() || indent.strip(line).is_some()
}
