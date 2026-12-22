use memchr::memchr;

use crate::display_width;

pub(crate) const NONE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupId(pub(crate) u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Source,
    Scratch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Text {
    pub origin: Origin,
    pub start: u32,
    pub end: u32,
}

/// When a line break or indent takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Breaks {
    /// With the group that directly contains it.
    WithGroup,
    /// With the group that directly contains it, but only once the named group has broken.
    OnlyInside(GroupId),
}

/// How a group chooses between one line and several.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Breaks when its contents do not fit on the rest of the line.
    Fits,
    /// Always breaks.
    Broken,
    /// Behaves like `Fits` once the named group has broken, and otherwise like its parent.
    OnlyInside(GroupId),
    /// Decides for itself even when the named group stays on one line, so a bracket inside
    /// optional parentheses can break without adding them.
    Independent(GroupId),
    /// Stays on one line while its `Independent` groups can absorb the overflow.
    Optional,
    /// Like `Optional`, and decides for itself like `Independent`.
    OptionalInside(GroupId),
    /// Like `Optional`, but breaks only when breaking makes the contents fit.
    BestFit,
    /// Holds one `Independent` group. When the contents do not fit on a line of their own,
    /// only that inner group breaks.
    Hug,
    /// A left side, then a `BestFit` right side. The left side breaks only as a last resort.
    Assignment,
}

/// A place in a document where the text depends on whether the group breaks.
#[derive(Debug, Clone, Copy)]
pub struct Choice {
    at: usize,
    width: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tag {
    Text,
    LongText,
    Static,
    Space,
    Line,
    Hard,
    Open,
    Close,
    Indent,
    Dedent,
    IfBroken,
    Suffix,
    FlatOnly,
    BrokenOnly,
    Joint,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Element {
    pub(crate) tag: Tag,
    pub(crate) kind: Kind,
    pub(crate) flags: u8,
    pub(crate) byte: u8,
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) before: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Plain,
    Conditional,
    Independent,
    Optional,
    BestFit,
    Hug,
    Assignment,
}

pub(crate) const SCRATCH: u8 = 1;
pub(crate) const SPACE: u8 = 1;
pub(crate) const FORCED: u8 = 2;
pub(crate) const INNER_FORCED: u8 = 4;
pub(crate) const BROKEN: u8 = 8;

/// A flat description of one statement's layout, reused between statements.
#[derive(Debug, Default)]
pub struct Doc {
    pub(crate) elements: Vec<Element>,
    pub(crate) scratch: Vec<u8>,
    open: Vec<u32>,
    width: u32,
}

impl Doc {
    pub fn clear(&mut self) {
        self.elements.clear();
        self.open.clear();
        self.width = 0;
    }

    pub fn clear_scratch(&mut self) {
        self.scratch.clear();
    }

    pub fn scratch(&mut self) -> &mut Vec<u8> {
        &mut self.scratch
    }

    pub fn bytes<'a>(&'a self, source: &'a [u8], text: Text) -> &'a [u8] {
        let from = match text.origin {
            Origin::Source => source,
            Origin::Scratch => &self.scratch,
        };
        &from[text.start as usize..text.end as usize]
    }

    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    pub(crate) fn width_of(&self, at: usize) -> usize {
        let after = self
            .elements
            .get(at + 1)
            .map_or(self.width, |next| next.before);
        after.saturating_sub(self.elements[at].before) as usize
    }

    /// Whether nothing has been added since the last place a line can break.
    pub fn is_at_line_start(&self) -> bool {
        self.elements
            .iter()
            .rev()
            .find(|element| element.tag != Tag::Open)
            .is_some_and(|last| matches!(last.tag, Tag::Line | Tag::Hard))
    }

    fn push(&mut self, tag: Tag, flags: u8, byte: u8, start: u32, end: u32) {
        self.elements.push(Element {
            tag,
            kind: Kind::Plain,
            flags,
            byte,
            start,
            end,
            before: self.width,
        });
    }

    /// Adds text whose display width is already known and that holds no line break.
    pub fn text(&mut self, text: Text, width: usize) {
        let flags = if text.origin == Origin::Scratch {
            SCRATCH
        } else {
            0
        };
        self.push(Tag::Text, flags, 0, text.start, text.end);
        self.width = self.width.saturating_add(width as u32);
    }

    /// Adds text that may span lines. A line break inside it breaks every group around it.
    pub fn long_text(&mut self, source: &[u8], text: Text) {
        let bytes = self.bytes(source, text);
        if memchr(b'\n', bytes).is_none() {
            let width = display_width(bytes);
            return self.text(text, width);
        }
        let flags = if text.origin == Origin::Scratch {
            SCRATCH
        } else {
            0
        };
        self.push(Tag::LongText, flags, 0, text.start, text.end);
        self.break_parent();
    }

    pub fn byte(&mut self, byte: u8) {
        self.push(Tag::Static, 0, byte, 0, 0);
        self.width = self.width.saturating_add(1);
    }

    pub fn space(&mut self) {
        self.push(Tag::Space, 0, 0, 0, 0);
        self.width = self.width.saturating_add(1);
    }

    /// Adds a place to break, which is `space` or nothing when it stays on the line.
    pub fn line(&mut self, space: bool, breaks: Breaks) {
        self.push(Tag::Line, u8::from(space), 0, condition(breaks), 0);
        self.width = self.width.saturating_add(u32::from(space));
    }

    pub fn hard_line(&mut self) {
        self.push(Tag::Hard, 0, 0, 0, 0);
        self.break_parent();
    }

    pub fn indent(&mut self, breaks: Breaks) {
        self.push(Tag::Indent, 0, 0, condition(breaks), 0);
    }

    pub fn dedent(&mut self, breaks: Breaks) {
        self.push(Tag::Dedent, 0, 0, condition(breaks), 0);
    }

    /// Adds a byte that appears only when the group that directly contains it breaks.
    pub fn if_broken(&mut self, byte: u8) {
        self.push(Tag::IfBroken, 0, byte, NONE, 0);
    }

    /// Adds a byte that appears only when the named group breaks.
    pub fn if_group_broken(&mut self, byte: u8, group: GroupId) {
        self.push(Tag::IfBroken, 0, byte, group.0, 0);
    }

    /// Adds a comment that runs to the end of the line. `reserved` columns count against the
    /// line width.
    pub fn suffix(&mut self, text: Text, reserved: usize) {
        let flags = if text.origin == Origin::Scratch {
            SCRATCH
        } else {
            0
        };
        self.push(Tag::Suffix, flags, 0, text.start, text.end);
        if let Some(last) = self.elements.last_mut() {
            last.byte = reserved.min(255) as u8;
        }
    }

    /// Starts text used only while the surrounding group stays on one line. Follow it with
    /// `or_when_broken` and then `end_choice`.
    pub fn when_flat(&mut self, breaks: Breaks) -> Choice {
        let at = self.elements.len();
        self.push(Tag::FlatOnly, 0, 0, condition(breaks), 0);
        Choice { at, width: 0 }
    }

    pub fn or_when_broken(&mut self, choice: Choice) -> Choice {
        let at = self.elements.len();
        self.elements[choice.at].end = at as u32;
        let start = self.elements[choice.at].start;
        self.push(Tag::BrokenOnly, 0, 0, start, 0);
        Choice {
            at,
            width: self.width,
        }
    }

    pub fn end_choice(&mut self, choice: Choice) {
        let at = self.elements.len() as u32;
        self.elements[choice.at].end = at;
        self.push(Tag::Joint, 0, 0, 0, 0);
        self.width = choice.width;
    }

    pub fn break_parent(&mut self) {
        if let Some(&group) = self.open.last() {
            self.elements[group as usize].flags |= FORCED;
        }
    }

    pub fn open(&mut self, group: Group) -> GroupId {
        let id = self.elements.len() as u32;
        let (kind, start, flags) = match group {
            Group::Fits => (Kind::Plain, NONE, 0),
            Group::Broken => (Kind::Plain, NONE, FORCED),
            Group::OnlyInside(GroupId(outer)) => (Kind::Conditional, outer, 0),
            Group::Independent(GroupId(outer)) => (Kind::Independent, outer, 0),
            Group::Optional => (Kind::Optional, NONE, 0),
            Group::OptionalInside(GroupId(outer)) => (Kind::Optional, outer, 0),
            Group::BestFit => (Kind::BestFit, NONE, 0),
            Group::Hug => (Kind::Hug, NONE, 0),
            Group::Assignment => (Kind::Assignment, NONE, 0),
        };
        self.push(Tag::Open, flags, 0, start, 0);
        self.elements[id as usize].kind = kind;
        self.open.push(id);
        GroupId(id)
    }

    pub fn close(&mut self) {
        let Some(id) = self.open.pop() else { return };
        let end = self.elements.len() as u32;
        self.push(Tag::Close, 0, 0, id, 0);
        let group = &mut self.elements[id as usize];
        group.end = end;
        let forced = group.flags & (FORCED | INNER_FORCED);
        let passes = match group.kind {
            _ if forced == 0 => return,
            Kind::Independent => INNER_FORCED,
            Kind::Plain => FORCED,
            _ if forced & FORCED != 0 => FORCED,
            _ => INNER_FORCED,
        };
        if let Some(&parent) = self.open.last() {
            self.elements[parent as usize].flags |= passes;
        }
    }
}

fn condition(breaks: Breaks) -> u32 {
    match breaks {
        Breaks::WithGroup => NONE,
        Breaks::OnlyInside(GroupId(group)) => group,
    }
}
