use xfmt_layout::{Breaks, Doc, Group, Origin, Page, Printer, Text, display_width};

use crate::Widths;

/// What stands between a piece of text and the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gap {
    None,
    Space,
    /// A space that turns into a line break only if the text after it doesn't fit.
    Fill,
    /// A space that turns into a line break together with the others in its brackets.
    Line,
    /// A line break.
    Hard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Text,
    Open,
    Close,
    Comma,
}

/// A piece of text that never breaks.
#[derive(Debug, Clone, Copy)]
pub(super) struct Atom {
    pub(super) role: Role,
    pub(super) gap: Gap,
    pub(super) text: Text,
    pub(super) width: u32,
    /// Whether it starts a part that has several words.
    pub(super) starts_words: bool,
}

/// How the parts between the outermost commas share lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    /// All on one line if they fit. Otherwise as many as fit on each line, below the name.
    Fill,
    /// Each on its own line, below the name.
    Rows,
    /// Like `Fill`, but broken where the source is and without steps.
    Grid,
    /// Continued on the next line, one step in.
    Continue,
}

/// Where atoms are written.
#[derive(Debug, Clone, Copy)]
pub(super) struct Place {
    pub(super) indent: usize,
    pub(super) column: usize,
    /// What follows them on the last line.
    pub(super) tail: &'static [u8],
    pub(super) follows_name: bool,
}

/// Lays out a value or a selector. Its buffers are reused.
#[derive(Default)]
pub(super) struct Atoms {
    pub(super) list: Vec<Atom>,
    /// Text that differs from the source.
    pub(super) scratch: Vec<u8>,
    widths: Widths,
    doc: Doc,
    printer: Printer,
    levels: Vec<Level>,
    starts: Vec<usize>,
}

impl Atoms {
    pub(super) fn start(&mut self, widths: Widths) {
        self.widths = widths;
    }

    pub(super) fn clear(&mut self) {
        self.list.clear();
        self.scratch.clear();
    }

    pub(super) fn push(&mut self, role: Role, gap: Gap, start: usize, end: usize, source: &[u8]) {
        let width = display_width(&source[start..end]) as u32;
        self.list.push(Atom {
            role,
            gap,
            text: Text {
                origin: Origin::Source,
                start: start as u32,
                end: end as u32,
            },
            width,
            starts_words: false,
        });
    }

    /// Adds what `write` appends to the scratch buffer.
    pub(super) fn push_new(&mut self, role: Role, gap: Gap, write: impl FnOnce(&mut Vec<u8>)) {
        let start = self.scratch.len();
        write(&mut self.scratch);
        let end = self.scratch.len();
        self.list.push(Atom {
            role,
            gap,
            text: Text {
                origin: Origin::Scratch,
                start: start as u32,
                end: end as u32,
            },
            width: display_width(&self.scratch[start..end]) as u32,
            starts_words: false,
        });
    }

    fn flat_width(&self) -> usize {
        self.list
            .iter()
            .map(|atom| (atom.width + u32::from(atom.gap != Gap::None)) as usize)
            .sum()
    }

    /// Writes the atoms, with a space or a line break before them if they follow a name.
    pub(super) fn write(&mut self, source: &[u8], shape: Shape, place: Place, out: &mut Vec<u8>) {
        let lead = usize::from(place.follows_name);
        let has_rows = shape == Shape::Rows || self.list.iter().any(|atom| atom.gap == Gap::Hard);
        let flat_end = place.column + lead + self.flat_width() + place.tail.len();
        if !has_rows && flat_end <= self.widths.line {
            if place.follows_name {
                out.push(b' ');
            }
            self.write_flat(source, out);
            out.extend_from_slice(place.tail);
            return;
        }
        self.describe(shape, place);
        let page = Page {
            limit: self.widths.line,
            indent_width: self.widths.indent,
            indent: place.indent,
            column: place.column,
        };
        self.printer.print(&mut self.doc, source, page, out);
    }

    fn write_flat(&self, source: &[u8], out: &mut Vec<u8>) {
        for atom in &self.list {
            if atom.gap != Gap::None {
                out.push(b' ');
            }
            let from = match atom.text.origin {
                Origin::Source => source,
                Origin::Scratch => &self.scratch,
            };
            out.extend_from_slice(&from[atom.text.start as usize..atom.text.end as usize]);
        }
    }

    /// Finds the parts between commas and brackets that have several words.
    fn mark_words(&mut self) {
        self.starts.clear();
        self.starts.push(0);
        for index in 0..self.list.len() {
            let atom = self.list[index];
            if atom.role == Role::Close {
                self.starts.pop();
            } else if let Some(&start) = self.starts.last()
                && start < index
                && matches!(atom.gap, Gap::Fill | Gap::Line | Gap::Hard)
            {
                self.list[start].starts_words = true;
            }
            match atom.role {
                Role::Open => self.starts.push(index + 1),
                Role::Comma => {
                    self.starts.pop();
                    self.starts.push(index + 1);
                }
                Role::Text | Role::Close => {}
            }
        }
    }

    /// Describes the breaks in the way Prettier nests its groups and fills.
    fn describe(&mut self, shape: Shape, place: Place) {
        self.mark_words();
        self.doc.clear();
        self.doc.scratch().clone_from(&self.scratch);
        let room = self.widths.line.saturating_sub(place.indent) as u32;
        let mut parts = Parts {
            doc: &mut self.doc,
            levels: &mut self.levels,
            shape,
            room,
            width: 0,
        };
        parts.doc.open(match shape {
            Shape::Rows => Group::Broken,
            Shape::Fill | Shape::Grid | Shape::Continue => Group::Fits,
        });
        parts.levels.clear();
        if shape != Shape::Continue {
            parts.doc.indent(Breaks::WithGroup);
            parts.doc.line(true, Breaks::WithGroup);
        } else if place.follows_name {
            parts.doc.space();
        }
        parts.start(
            Lead::None,
            self.list.first().is_some_and(|atom| atom.starts_words),
        );
        let mut last = None;
        for (index, atom) in self.list.iter().enumerate() {
            let next = self.list.get(index + 1);
            let next_has_words = next.is_some_and(|next| next.starts_words);
            parts.add(*atom, last, next_has_words);
            last = Some(atom.role);
        }
        parts.end();
        if shape != Shape::Continue {
            self.doc.dedent(Breaks::WithGroup);
        }
        self.doc.close();
        for &byte in place.tail {
            self.doc.byte(byte);
        }
    }
}

/// How a part after a comma starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lead {
    None,
    Line,
    /// A line break only if the part doesn't fit.
    Fill,
}

#[derive(Debug, Clone, Copy)]
struct Level {
    lead: Lead,
    is_indented: bool,
    /// Whether a `Fill` gap opened a group that is not closed yet.
    is_filling: bool,
    /// The columns before what is being filled in.
    from: u32,
}

struct Parts<'a> {
    doc: &'a mut Doc,
    levels: &'a mut Vec<Level>,
    shape: Shape,
    room: u32,
    width: u32,
}

impl Parts<'_> {
    fn add(&mut self, atom: Atom, last: Option<Role>, next_has_words: bool) {
        if last == Some(Role::Comma) && atom.role != Role::Close {
            let lead = if self.levels.len() == 1 && self.shape == Shape::Fill {
                Lead::Fill
            } else {
                Lead::Line
            };
            self.end();
            self.start(lead, atom.starts_words);
        } else {
            self.gap(atom.gap);
        }
        let starts_part = matches!(last, None | Some(Role::Open | Role::Comma));
        match atom.role {
            Role::Close => {
                self.end();
                self.doc.dedent(Breaks::WithGroup);
                self.doc.line(false, Breaks::WithGroup);
                self.doc.text(atom.text, atom.width as usize);
                self.doc.close();
            }
            Role::Open => {
                self.doc.open(Group::Fits);
                self.text(atom, starts_part);
                self.doc.indent(Breaks::WithGroup);
                self.doc.line(false, Breaks::WithGroup);
                self.start(Lead::None, next_has_words);
            }
            Role::Text | Role::Comma => self.text(atom, starts_part),
        }
        self.width += atom.width;
    }

    /// Writes text. The indent of a part starts after its first text, which stays outside.
    fn text(&mut self, atom: Atom, starts_part: bool) {
        self.doc.text(atom.text, atom.width as usize);
        if starts_part && self.levels.last().is_some_and(|level| level.is_indented) {
            self.doc.indent(Breaks::WithGroup);
        }
    }

    fn gap(&mut self, gap: Gap) {
        match gap {
            Gap::None => return,
            Gap::Space => self.doc.space(),
            Gap::Line => self.doc.line(true, Breaks::WithGroup),
            Gap::Hard => self.doc.hard_line(),
            Gap::Fill => {
                let group = self.group_after_wide_text();
                if let Some(level) = self.levels.last_mut() {
                    level.from = self.width;
                    if std::mem::replace(&mut level.is_filling, true) {
                        self.doc.close();
                    }
                }
                self.doc.open(group);
                self.doc.line(true, Breaks::WithGroup);
            }
        }
        self.width += 1;
    }

    /// Text that takes several lines itself is followed by a line break.
    fn group_after_wide_text(&self) -> Group {
        let from = self.levels.last().map_or(0, |level| level.from);
        if self.width - from > self.room {
            Group::Broken
        } else {
            Group::Fits
        }
    }

    /// Starts what lies between two commas or brackets, whose further lines go one step in.
    fn start(&mut self, lead: Lead, has_words: bool) {
        match lead {
            Lead::None => {}
            Lead::Line => self.doc.line(true, Breaks::WithGroup),
            Lead::Fill => {
                self.doc.open(Group::Fits);
                self.doc.line(true, Breaks::WithGroup);
            }
        }
        self.doc.open(Group::Fits);
        let is_indented = has_words && (self.shape != Shape::Grid || !self.levels.is_empty());
        self.levels.push(Level {
            lead,
            is_indented,
            is_filling: false,
            from: self.width,
        });
    }

    fn end(&mut self) {
        let Some(level) = self.levels.pop() else {
            return;
        };
        if level.is_filling {
            self.doc.close();
        }
        if level.is_indented {
            self.doc.dedent(Breaks::WithGroup);
        }
        self.doc.close();
        if level.lead == Lead::Fill {
            self.doc.close();
        }
    }
}
