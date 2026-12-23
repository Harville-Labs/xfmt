use memchr::memrchr;
use xfmt_layout::{display_width, write_spaces};

use crate::Widths;

use super::doc::{
    BROKEN, Doc, ENCLOSING, Element, FLAT, FORCED, HUG, INEXACT, MIXED, MODES, TARGET_FORCED, Tag,
    kind,
};

#[derive(Debug, Clone, Copy)]
struct Frame {
    mode: u8,
    /// Whether the last item of a fill stayed on one line.
    is_item_flat: bool,
}

impl Frame {
    fn new(mode: u8) -> Self {
        Self {
            mode,
            is_item_flat: true,
        }
    }
}

/// Lays out documents. Holds only reusable buffers.
#[derive(Debug, Default)]
pub(crate) struct Printer {
    frames: Vec<Frame>,
    measured: Vec<u8>,
    suffixes: Vec<(u32, u32)>,
    column: usize,
    indent: usize,
    line_indent: usize,
    widths: Widths,
    /// The columns that the current line may take, which is no limit in some places.
    limit: usize,
    at_line_start: bool,
    remeasures: bool,
}

impl Printer {
    pub(crate) fn print(
        &mut self,
        doc: &mut Doc,
        source: &[u8],
        widths: Widths,
        out: &mut Vec<u8>,
    ) {
        self.frames.clear();
        self.frames.push(Frame::new(BROKEN));
        self.suffixes.clear();
        (self.column, self.indent, self.line_indent) = (0, 0, 0);
        self.widths = widths;
        self.limit = widths.line;
        self.at_line_start = true;
        self.remeasures = false;
        let mut at = 0;
        while at < doc.elements.len() {
            at = self.element(doc, at, source, out);
        }
        self.flush_suffixes(source, out);
    }

    fn write(&mut self, bytes: &[u8], width: usize, out: &mut Vec<u8>) {
        if self.at_line_start {
            write_spaces(out, self.line_indent);
            self.at_line_start = false;
        }
        append(bytes, out);
        self.column += width;
    }

    fn newline(&mut self, count: u8, source: &[u8], out: &mut Vec<u8>) {
        self.flush_suffixes(source, out);
        while out.last() == Some(&b' ') {
            out.pop();
        }
        out.extend_from_slice(if count > 1 { b"\n\n" } else { b"\n" });
        self.at_line_start = true;
        (self.column, self.line_indent) = (self.indent, self.indent);
        self.remeasures = true;
    }

    fn flush_suffixes(&mut self, source: &[u8], out: &mut Vec<u8>) {
        for index in 0..self.suffixes.len() {
            let (start, end) = self.suffixes[index];
            if !self.at_line_start && out.last() != Some(&b' ') {
                out.push(b' ');
            }
            self.write(
                source[start as usize..end as usize].trim_ascii_end(),
                0,
                out,
            );
        }
        self.suffixes.clear();
    }

    fn columns_of(&self, indentation: Element) -> usize {
        match indentation.b {
            0 => self.widths.indent,
            columns => columns as usize,
        }
    }

    fn mode(&self) -> u8 {
        self.frames.last().map_or(BROKEN, |frame| frame.mode)
    }

    #[inline]
    fn element(&mut self, doc: &mut Doc, at: usize, source: &[u8], out: &mut Vec<u8>) -> usize {
        let element = doc.elements[at];
        match element.tag {
            Tag::Text => {
                let bytes = &source[element.a as usize..element.b as usize];
                self.write(bytes, doc.width_of(at), out);
            }
            Tag::LongText => {
                let bytes = &source[element.a as usize..element.b as usize];
                self.write(bytes, 0, out);
                let last = memrchr(b'\n', bytes).map_or(0, |newline| newline + 1);
                self.column = display_width(&bytes[last..]);
            }
            Tag::Scratch => {
                let width = doc.width_of(at);
                let bytes = &doc.scratch[element.a as usize..element.b as usize];
                self.write(bytes, width, out);
            }
            Tag::Word => {
                let text = doc.words[element.a as usize];
                self.write(text.as_bytes(), text.len(), out);
            }
            Tag::Line | Tag::Space => {
                let mode = self.mode();
                if mode == BROKEN && applies(doc, element, mode) {
                    self.newline(1, source, out);
                } else if element.tag == Tag::Space {
                    self.write(b" ", 1, out);
                }
            }
            Tag::Hard => self.newline(element.value, source, out),
            Tag::Open => {
                let mode = self.open(doc, at);
                if mode == FLAT && element.flags & (MIXED | FORCED | TARGET_FORCED) == 0 {
                    return self.on_one_line(doc, at, source, out);
                }
                self.frames.push(Frame::new(inner_mode(element, mode)));
            }
            Tag::Close => {
                let kind = doc.elements[element.a as usize].value;
                let closed = self.frames.pop();
                if kind == kind::ITEM
                    && let (Some(closed), Some(fill)) = (closed, self.frames.last_mut())
                {
                    fill.is_item_flat = closed.mode == FLAT;
                }
            }
            Tag::Indent => {
                if applies(doc, element, self.mode()) {
                    self.indent += self.columns_of(element);
                }
            }
            Tag::Dedent => {
                if applies(doc, element, self.mode()) {
                    self.indent = self.indent.saturating_sub(self.columns_of(element));
                }
            }
            Tag::Only => {
                if !applies(doc, element, self.mode()) {
                    return element.b as usize;
                }
            }
            Tag::EndOnly => {}
            Tag::Suffix => self.suffixes.push((element.a, element.b)),
            Tag::Boundary => {
                if !self.suffixes.is_empty() {
                    self.newline(1, source, out);
                }
            }
            Tag::Unlimited => self.limit = usize::MAX,
            Tag::Limited => self.limit = self.widths.line,
        }
        at + 1
    }

    /// Writes a group that stays on one line, up to the element that closes it. Returns that
    /// element.
    fn on_one_line(&mut self, doc: &mut Doc, at: usize, source: &[u8], out: &mut Vec<u8>) -> usize {
        self.frames.push(Frame::new(FLAT));
        let end = doc.elements[at].b as usize;
        let mut at = at + 1;
        if self.at_line_start && at < end {
            write_spaces(out, self.line_indent);
            self.at_line_start = false;
        }
        while at < end {
            let element = doc.elements[at];
            match element.tag {
                Tag::Text => {
                    let bytes = &source[element.a as usize..element.b as usize];
                    append(bytes, out);
                    self.column += doc.width_of(at);
                }
                Tag::Word => {
                    let text = doc.words[element.a as usize];
                    append(text.as_bytes(), out);
                    self.column += text.len();
                }
                Tag::Scratch => {
                    out.extend_from_slice(&doc.scratch[element.a as usize..element.b as usize]);
                    self.column += doc.width_of(at);
                }
                Tag::Space => {
                    out.push(b' ');
                    self.column += 1;
                }
                Tag::Open => set_mode(doc, at, FLAT),
                Tag::Only if !applies(doc, element, FLAT) => at = element.b as usize,
                _ => {}
            }
            at += 1;
        }
        end
    }

    fn open(&mut self, doc: &mut Doc, at: usize) -> u8 {
        let group = doc.elements[at];
        let outer = self.mode();
        let is_flat = outer != BROKEN && !self.remeasures;
        let is_forced_wrapper = group.value == kind::WRAPPER && group.flags & FORCED != 0;
        let mode = match group.value {
            kind::ITEM => {
                let fits =
                    group.flags & FORCED == 0 && self.column + doc.width_of_group(at) <= self.limit;
                if fits { FLAT } else { BROKEN }
            }
            kind::SEPARATOR => self.separator(doc, at),
            kind::FILL if outer == BROKEN => BROKEN,
            _ if is_flat && !is_forced_wrapper || group.value == kind::TARGET && outer == HUG => {
                settled(doc, group, FLAT, outer)
            }
            _ => {
                self.remeasures = false;
                self.decide(doc, at)
            }
        };
        set_mode(doc, at, mode);
        mode
    }

    fn separator(&self, doc: &Doc, at: usize) -> u8 {
        let is_item_flat = self.frames.last().is_none_or(|fill| fill.is_item_flat);
        let next = doc.elements[at].b as usize + 1;
        let is_next_flat = doc
            .elements
            .get(next)
            .is_some_and(|next| next.tag == Tag::Open && next.flags & FORCED == 0);
        let fits = is_item_flat
            && is_next_flat
            && doc.elements[at].flags & FORCED == 0
            && self.column + doc.width_of_group(at) + doc.width_of_group(next) <= self.limit;
        if fits { FLAT } else { BROKEN }
    }

    fn decide(&mut self, doc: &mut Doc, at: usize) -> u8 {
        let group = doc.elements[at];
        let is_forced = group.flags & FORCED != 0;
        if group.value == kind::FLAT_IN_HUG && mode_of(doc, group.a) == HUG {
            return FLAT;
        }
        if group.value == kind::CHAIN && !is_forced && group.flags & TARGET_FORCED != 0 {
            set_mode(doc, at, FLAT);
            self.measured.clear();
            self.measured.push(FLAT);
            return if self.measure(doc, at + 1, self.column) {
                FLAT
            } else {
                BROKEN
            };
        }
        if group.value == kind::WRAPPER {
            return self.decide_wrapper(doc, at);
        }
        if group.value != kind::HUGGING {
            let fits = group.flags & (FORCED | TARGET_FORCED) == 0 && self.fits_flat(doc, at);
            return if fits { FLAT } else { BROKEN };
        }
        if is_forced {
            return BROKEN;
        }
        if group.flags & TARGET_FORCED == 0 && self.fits_flat(doc, at) {
            return FLAT;
        }
        self.hug_if_it_fits(doc, at)
    }

    fn decide_wrapper(&mut self, doc: &mut Doc, at: usize) -> u8 {
        let group = doc.elements[at];
        if group.flags & (FORCED | TARGET_FORCED) != 0 {
            return self.hug_if_it_fits(doc, at);
        }
        if self.fits_flat(doc, at) {
            return FLAT;
        }
        let width = doc.width_of_group(at) - "()".len() + ",".len();
        if self.indent + self.widths.indent + width <= self.limit {
            return BROKEN;
        }
        self.hug_if_it_fits(doc, at)
    }

    /// Hugs if everything up to the first line break inside then fits on this line.
    fn hug_if_it_fits(&mut self, doc: &mut Doc, at: usize) -> u8 {
        let group = doc.elements[at];
        set_mode(doc, at, HUG);
        self.measured.clear();
        self.measured.push(inner_mode(group, HUG));
        if self.measure(doc, at + 1, self.column) {
            HUG
        } else {
            BROKEN
        }
    }

    fn fits_flat(&mut self, doc: &mut Doc, at: usize) -> bool {
        let group = doc.elements[at];
        self.measured.clear();
        if group.flags & INEXACT != 0 {
            set_mode(doc, at, FLAT);
            self.measured.push(FLAT);
            return self.measure(doc, at + 1, self.column);
        }
        let column = self.column + doc.width_of_group(at);
        set_mode(doc, at, FLAT);
        column <= self.limit && self.measure(doc, group.b as usize + 1, column)
    }

    /// Whether everything up to the next possible line break fits on this line.
    fn measure(&mut self, doc: &mut Doc, from: usize, column: usize) -> bool {
        let mut column = column;
        let mut outer = self.frames.len();
        let mut at = from;
        let mut has_suffix = !self.suffixes.is_empty();
        while let Some(&element) = doc.elements.get(at) {
            let mode = match self.measured.last() {
                Some(&mode) => mode,
                None if outer == 0 => return true,
                None => self.frames[outer - 1].mode,
            };
            match element.tag {
                Tag::Text | Tag::Scratch | Tag::Word => column += doc.width_of(at),
                Tag::LongText => return column + doc.width_of(at) <= self.limit,
                Tag::Line | Tag::Space => {
                    if mode == BROKEN && applies(doc, element, mode) {
                        return true;
                    }
                    column += usize::from(element.tag == Tag::Space);
                }
                Tag::Hard => return true,
                Tag::Open => {
                    let context = if mode == BROKEN { BROKEN } else { FLAT };
                    let inner = settled(doc, element, context, mode);
                    set_mode(doc, at, inner);
                    self.measured.push(inner_mode(element, inner));
                }
                Tag::Close => {
                    if self.measured.pop().is_none() {
                        outer -= 1;
                    }
                }
                Tag::Only => {
                    if !applies(doc, element, mode) {
                        at = element.b as usize;
                        continue;
                    }
                }
                Tag::Suffix => has_suffix = true,
                Tag::Boundary if has_suffix => return true,
                Tag::Limited if self.limit == usize::MAX => return true,
                _ => {}
            }
            if column > self.limit {
                return false;
            }
            at += 1;
        }
        true
    }
}

/// Adds text that is mostly a few bytes long, for which a call to copy it costs more than the
/// copy.
#[inline]
fn append(text: &[u8], out: &mut Vec<u8>) {
    const HALF: usize = size_of::<u64>();
    match text {
        [only] => out.push(*only),
        [first, second] => out.extend_from_slice(&[*first, *second]),
        _ if text.len() > 2 * HALF => out.extend_from_slice(text),
        _ => match (text.first_chunk::<HALF>(), text.last_chunk::<HALF>()) {
            (Some(start), Some(end)) => {
                out.extend_from_slice(start);
                out.truncate(out.len() + text.len() - 2 * HALF);
                out.extend_from_slice(end);
            }
            _ => out.extend(text),
        },
    }
}

impl Doc {
    pub(super) fn width_of_group(&self, at: usize) -> usize {
        let group = self.elements[at];
        let end = self.elements[group.b as usize];
        end.before.saturating_sub(group.before) as usize
    }
}

/// The mode for what is inside a group. The contents of a hugging wrapper decide for themselves.
fn inner_mode(group: Element, mode: u8) -> u8 {
    if group.value == kind::WRAPPER && mode == HUG {
        BROKEN
    } else {
        mode
    }
}

/// The mode of a group that does not decide for itself.
fn settled(doc: &Doc, group: Element, context: u8, outer: u8) -> u8 {
    let is_forced = group.flags & (FORCED | TARGET_FORCED) != 0;
    match group.value {
        kind::TARGET if outer == HUG => BROKEN,
        kind::WHOLE if !is_forced => FLAT,
        kind::FLAT_IN_HUG if mode_of(doc, group.a) == HUG => FLAT,
        kind::HUGGING if group.flags & FORCED == 0 && is_forced && context == FLAT => HUG,
        kind::CHAIN if group.flags & FORCED == 0 => context,
        _ if is_forced => BROKEN,
        _ => context,
    }
}

fn mode_of(doc: &Doc, group: u32) -> u8 {
    doc.elements[group as usize].flags & MODES
}

fn set_mode(doc: &mut Doc, at: usize, mode: u8) {
    let flags = &mut doc.elements[at].flags;
    *flags = *flags & !MODES | mode;
}

fn applies(doc: &Doc, element: Element, enclosing: u8) -> bool {
    let mode = if element.a == ENCLOSING {
        enclosing
    } else {
        mode_of(doc, element.a)
    };
    mode & element.value != 0
}
