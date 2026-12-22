use memchr::memrchr;

use crate::{
    display_width,
    doc::{BROKEN, Doc, Element, FORCED, INNER_FORCED, Kind, NONE, SCRATCH, SPACE, Tag},
};

const SPACES: [u8; 64] = [b' '; 64];
const COMMENT_GAP: usize = 2;
const MEASURED_BYTES: usize = 1024;

/// Where a statement starts and how much room it has.
#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub limit: usize,
    pub indent_width: usize,
    /// Columns of indentation for the statement.
    pub indent: usize,
    /// Column of the first element. It equals `indent` unless text already precedes it.
    pub column: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Flat,
    Broken,
}

#[derive(Debug, Clone, Copy)]
struct Frame {
    mode: Mode,
    /// Whether to go on measuring after the first line break.
    every_line: bool,
    /// Where the closing bracket is, for a group whose contents need no measuring because it
    /// can break on its own.
    resume: Option<u32>,
}

impl Frame {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            every_line: false,
            resume: None,
        }
    }
}

/// Lays out documents. Holds only reusable buffers.
#[derive(Debug, Default)]
pub struct Printer {
    frames: Vec<Frame>,
    measured: Vec<Frame>,
    suffixes: Vec<Element>,
}

struct Cursor<'a> {
    page: Page,
    source: &'a [u8],
    out: &'a mut Vec<u8>,
    column: usize,
    indent: usize,
    space: bool,
    at_line_start: bool,
}

impl Cursor<'_> {
    fn write(&mut self, bytes: &[u8], width: usize) {
        if self.at_line_start {
            write_spaces(self.out, self.indent);
            self.at_line_start = false;
        } else if self.space {
            self.out.push(b' ');
        }
        self.space = false;
        self.out.extend_from_slice(bytes);
        self.column += width;
    }

    fn blank(&mut self) {
        self.space = true;
        self.column += 1;
    }

    fn newline(&mut self) {
        self.out.push(b'\n');
        self.space = false;
        self.at_line_start = true;
        self.column = self.indent;
    }
}

pub fn write_spaces(out: &mut Vec<u8>, mut count: usize) {
    while count > SPACES.len() {
        out.extend_from_slice(&SPACES);
        count -= SPACES.len();
    }
    out.extend_from_slice(&SPACES[..count]);
}

impl Printer {
    pub fn print(&mut self, doc: &mut Doc, source: &[u8], page: Page, out: &mut Vec<u8>) {
        self.frames.clear();
        self.frames.push(Frame::new(Mode::Broken));
        self.suffixes.clear();
        let mut cursor = Cursor {
            page,
            source,
            out,
            column: page.column,
            indent: page.indent,
            space: false,
            at_line_start: false,
        };
        let mut at = 0;
        while at < doc.elements.len() {
            at = self.element(doc, at, &mut cursor);
        }
        self.flush_suffixes(doc, &mut cursor);
    }

    fn element(&mut self, doc: &mut Doc, at: usize, cursor: &mut Cursor) -> usize {
        let element = doc.elements[at];
        let mode = self.frames.last().map_or(Mode::Broken, |frame| frame.mode);
        match element.tag {
            Tag::Text | Tag::LongText => {
                let bytes = element_bytes(doc, cursor.source, element);
                if element.tag == Tag::Text {
                    cursor.write(bytes, doc.width_of(at));
                } else {
                    cursor.write(bytes, 0);
                    let last = memrchr(b'\n', bytes).map_or(0, |newline| newline + 1);
                    cursor.column = display_width(&bytes[last..]);
                }
            }
            Tag::Static => cursor.write(&[element.byte], 1),
            Tag::Space => cursor.blank(),
            Tag::Line => {
                if mode == Mode::Broken && is_active(doc, element) {
                    self.newline(doc, cursor);
                } else if element.flags & SPACE != 0 {
                    cursor.blank();
                }
            }
            Tag::Hard => self.newline(doc, cursor),
            Tag::Open => {
                let mode = self.choose(doc, at, mode, cursor);
                self.frames.push(Frame::new(mode));
            }
            Tag::Close => {
                self.frames.pop();
            }
            Tag::Indent => {
                if is_active(doc, element) {
                    cursor.indent += cursor.page.indent_width;
                }
            }
            Tag::Dedent => {
                if is_active(doc, element) {
                    cursor.indent -= cursor.page.indent_width;
                }
            }
            Tag::IfBroken => {
                if is_shown(doc, element, mode) {
                    cursor.write(&[element.byte], 1);
                }
            }
            Tag::Suffix => {
                self.suffixes.push(element);
                cursor.column += usize::from(element.byte);
            }
            Tag::FlatOnly | Tag::BrokenOnly => return after_choice(doc, at, mode),
            Tag::Joint => {}
        }
        at + 1
    }

    fn newline(&mut self, doc: &Doc, cursor: &mut Cursor) {
        self.flush_suffixes(doc, cursor);
        cursor.newline();
    }

    fn flush_suffixes(&mut self, doc: &Doc, cursor: &mut Cursor) {
        for comment in self.suffixes.drain(..) {
            if !cursor.at_line_start {
                write_spaces(cursor.out, COMMENT_GAP);
                cursor.space = false;
            }
            cursor.write(element_bytes(doc, cursor.source, comment), 0);
        }
    }

    fn choose(&mut self, doc: &mut Doc, at: usize, outer: Mode, cursor: &Cursor) -> Mode {
        let group = doc.elements[at];
        let decides = matches!(
            group.kind,
            Kind::Optional | Kind::BestFit | Kind::Hug | Kind::Assignment
        );
        let outer = if group.kind == Kind::Optional && !is_active(doc, group) {
            Mode::Broken
        } else {
            outer
        };
        let mode = match group.kind {
            _ if decides && outer == Mode::Flat && group.byte == 0 => Mode::Flat,
            Kind::Plain => self.fits_plainly(doc, at, outer, cursor),
            Kind::Conditional if !is_active(doc, group) => outer,
            Kind::Conditional => self.fits_plainly(doc, at, outer, cursor),
            Kind::Independent => {
                let measured = if is_active(doc, group) {
                    outer
                } else {
                    Mode::Broken
                };
                self.fits_plainly(doc, at, measured, cursor)
            }
            Kind::Optional => {
                let fits = group.flags & FORCED == 0 && self.fits_in(doc, at, cursor);
                broken_unless(fits)
            }
            Kind::BestFit if group.byte != 0 => broken_unless(group.byte == 1),
            Kind::BestFit => {
                let flat = self.fits_in(doc, at, cursor);
                broken_unless(flat || !self.fits_alone(doc, at, cursor))
            }
            Kind::Hug => self.choose_hug(doc, at, cursor),
            Kind::Assignment => self.choose_assignment(doc, at, cursor),
        };
        set_mode(doc, at, mark(group, mode, outer));
        mode
    }

    fn choose_hug(&mut self, doc: &mut Doc, at: usize, cursor: &Cursor) -> Mode {
        let group = doc.elements[at];
        if group.flags & FORCED != 0 {
            return Mode::Broken;
        }
        if group.flags & INNER_FORCED == 0 {
            if self.fits_plainly(doc, at, Mode::Broken, cursor) == Mode::Flat {
                return Mode::Flat;
            }
            let end = doc.elements[group.end as usize];
            let width = (end.before - group.before) as usize;
            if cursor.indent + cursor.page.indent_width + width <= cursor.page.limit {
                return Mode::Broken;
            }
        }
        broken_unless(self.fits_first_line(doc, at, cursor))
    }

    fn fits_first_line(&mut self, doc: &mut Doc, at: usize, cursor: &Cursor) -> bool {
        set_mode(doc, at, Mode::Flat);
        self.measured.clear();
        self.measured.push(Frame::new(Mode::Broken));
        self.measure(doc, at + 1, cursor.column, cursor)
    }

    fn choose_assignment(&mut self, doc: &mut Doc, at: usize, cursor: &Cursor) -> Mode {
        let end = doc.elements[at].end as usize;
        let value = doc.elements[end - 1].start as usize;
        if doc.elements[at].flags & FORCED == 0 {
            set_mode(doc, value, Mode::Flat);
            if self.fits_in(doc, at, cursor) {
                doc.elements[value].byte = 1;
                return Mode::Flat;
            }
            let left = (doc.elements[value].before - doc.elements[at].before) as usize;
            let can_break = doc.elements[at..value].iter().any(|e| e.tag == Tag::Line);
            let has_room = cursor.column + left < cursor.page.limit;
            if has_room && (can_break || self.fits_alone(doc, value, cursor)) {
                doc.elements[value].byte = 2;
                return Mode::Flat;
            }
        }
        doc.elements[value].byte = 1;
        Mode::Broken
    }

    fn fits_plainly(&mut self, doc: &mut Doc, at: usize, outer: Mode, cursor: &Cursor) -> Mode {
        let group = doc.elements[at];
        if outer == Mode::Flat {
            return Mode::Flat;
        }
        if group.flags & (FORCED | INNER_FORCED) != 0 {
            return Mode::Broken;
        }
        let end = doc.elements[group.end as usize];
        let column = cursor.column + (end.before - group.before) as usize;
        self.measured.clear();
        broken_unless(
            column <= cursor.page.limit
                && self.measure(doc, group.end as usize + 1, column, cursor),
        )
    }

    fn fits_in(&mut self, doc: &mut Doc, at: usize, cursor: &Cursor) -> bool {
        set_mode(doc, at, Mode::Flat);
        self.measured.clear();
        self.measured.push(Frame::new(Mode::Flat));
        self.measure(doc, at + 1, cursor.column, cursor)
    }

    fn fits_alone(&mut self, doc: &mut Doc, at: usize, cursor: &Cursor) -> bool {
        set_mode(doc, at, Mode::Broken);
        self.measured.clear();
        self.measured.push(Frame {
            every_line: true,
            ..Frame::new(Mode::Broken)
        });
        self.measure(doc, at + 1, cursor.column, cursor)
    }

    fn measure(&mut self, doc: &mut Doc, from: usize, column: usize, cursor: &Cursor) -> bool {
        let limit = cursor.page.limit;
        let mut column = column;
        let mut indent = cursor.indent;
        let mut outer = self.frames.len();
        let mut at = from;
        while let Some(&element) = doc.elements.get(at) {
            let frame = match self.measured.last() {
                Some(&frame) => frame,
                None if outer == 0 => return true,
                None => self.frames[outer - 1],
            };
            match element.tag {
                Tag::Text => {
                    column += doc.width_of(at);
                }
                Tag::LongText => {
                    let bytes = element_bytes(doc, cursor.source, element);
                    let bytes = &bytes[..bytes.len().min(MEASURED_BYTES)];
                    let fits = |line: &[u8], start: usize| start + display_width(line) <= limit;
                    let mut lines = bytes.split(|&byte| byte == b'\n');
                    let first = lines.next().unwrap_or_default();
                    if !frame.every_line || !fits(first, column) {
                        return fits(first, column);
                    }
                    let mut last = first;
                    for line in lines {
                        last = line;
                        if !fits(line, 0) {
                            return false;
                        }
                    }
                    column = display_width(last);
                }
                Tag::Static | Tag::Space => column += 1,
                Tag::Line | Tag::Hard => {
                    let breaks = frame.mode == Mode::Broken && is_active(doc, element);
                    if element.tag == Tag::Hard && !breaks || breaks && !frame.every_line {
                        return true;
                    }
                    if let (true, Some(end)) = (breaks, frame.resume) {
                        indent = indent.saturating_sub(cursor.page.indent_width);
                        column = indent;
                        at = end as usize;
                        continue;
                    }
                    if breaks {
                        column = indent;
                    } else {
                        column += usize::from(element.flags & SPACE != 0);
                    }
                }
                Tag::Open => {
                    let absorbs = matches!(element.kind, Kind::Independent | Kind::Optional)
                        && frame.mode == Mode::Flat
                        && !is_active(doc, element);
                    let frame = if element.kind == Kind::BestFit {
                        Frame {
                            mode: Mode::Flat,
                            ..frame
                        }
                    } else if absorbs {
                        let end = element.end - 1;
                        let line = doc.elements[end as usize - 1].tag;
                        Frame {
                            mode: Mode::Broken,
                            every_line: true,
                            resume: matches!(line, Tag::Line | Tag::Hard).then_some(end),
                        }
                    } else if element.flags & FORCED != 0 {
                        Frame {
                            mode: Mode::Broken,
                            ..frame
                        }
                    } else {
                        frame
                    };
                    set_mode(doc, at, mark(element, frame.mode, frame.mode));
                    self.measured.push(frame);
                }
                Tag::Close => {
                    if self.measured.pop().is_none() {
                        outer -= 1;
                    }
                }
                Tag::Indent if is_active(doc, element) => indent += cursor.page.indent_width,
                Tag::Dedent if is_active(doc, element) => {
                    indent = indent.saturating_sub(cursor.page.indent_width);
                }
                Tag::IfBroken => column += usize::from(is_shown(doc, element, frame.mode)),
                Tag::Suffix => column += usize::from(element.byte),
                Tag::FlatOnly | Tag::BrokenOnly => {
                    at = after_choice(doc, at, frame.mode);
                    continue;
                }
                Tag::Indent | Tag::Dedent | Tag::Joint => {}
            }
            if column > limit {
                return false;
            }
            at += 1;
        }
        true
    }
}

/// The mode to record for a group. A hug on a line that must stay whole is recorded as broken,
/// so that the group inside it follows that line instead of breaking by itself.
fn mark(group: Element, mode: Mode, outer: Mode) -> Mode {
    let is_free = group.flags & (FORCED | INNER_FORCED) == 0;
    if group.kind == Kind::Hug && outer == Mode::Flat && is_free {
        Mode::Broken
    } else {
        mode
    }
}

fn broken_unless(fits: bool) -> Mode {
    if fits { Mode::Flat } else { Mode::Broken }
}

fn set_mode(doc: &mut Doc, at: usize, mode: Mode) {
    let flags = &mut doc.elements[at].flags;
    match mode {
        Mode::Flat => *flags &= !BROKEN,
        Mode::Broken => *flags |= BROKEN,
    }
}

fn is_active(doc: &Doc, element: Element) -> bool {
    element.start == NONE || doc.elements[element.start as usize].flags & BROKEN != 0
}

fn is_shown(doc: &Doc, element: Element, mode: Mode) -> bool {
    if element.start == NONE {
        mode == Mode::Broken
    } else {
        is_active(doc, element)
    }
}

fn after_choice(doc: &Doc, at: usize, mode: Mode) -> usize {
    let element = doc.elements[at];
    let broken = mode == Mode::Broken && is_active(doc, element);
    if broken == (element.tag == Tag::BrokenOnly) {
        at + 1
    } else {
        element.end as usize
    }
}

fn element_bytes<'a>(doc: &'a Doc, source: &'a [u8], element: Element) -> &'a [u8] {
    let from = if element.flags & SCRATCH != 0 {
        &doc.scratch
    } else {
        source
    };
    &from[element.start as usize..element.end as usize]
}
