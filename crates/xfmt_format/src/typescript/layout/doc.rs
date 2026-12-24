use memchr::memchr;
use xfmt_layout::display_width;

pub(crate) const FLAT: u8 = 1;
pub(crate) const BROKEN: u8 = 2;
/// Arguments share their line with the brackets of the one argument that breaks.
pub(crate) const HUG: u8 = 4;

pub(super) const ENCLOSING: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Id(pub(super) u32);

/// The state a group must be in for part of a document to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct When {
    pub(super) group: u32,
    pub(super) modes: u8,
}

impl When {
    pub(crate) const ALWAYS: Self = Self {
        group: ENCLOSING,
        modes: FLAT | BROKEN | HUG,
    };
    pub(crate) const BROKEN: Self = Self::enclosing(BROKEN);
    pub(crate) const FLAT: Self = Self::enclosing(FLAT | HUG);

    const fn enclosing(modes: u8) -> Self {
        Self {
            group: ENCLOSING,
            modes,
        }
    }

    pub(crate) fn group(id: Id, modes: u8) -> Self {
        Self { group: id.0, modes }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    /// Breaks when its contents do not fit on the rest of the line.
    Fits,
    /// Always breaks.
    Broken,
    /// Tries one line, then breaking only its `Target`, then breaking everywhere.
    Hugging,
    /// The part of a `Hugging` group that can break alone.
    Target,
    /// Stays on one line while the named group hugs.
    FlatInHug(Id),
    /// Stays on one line even around contents that break, if everything before the break fits.
    Chain,
    /// Counts as one line when the text before it is measured.
    Whole,
    /// Breaks only when its contents then fit on a line of their own, and hugs them otherwise.
    Wrapper,
    /// Holds `Item` and `Separator` groups in turn, and puts as many on a line as fit.
    Fill,
    Item,
    Separator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Tag {
    Text,
    LongText,
    Scratch,
    Word,
    Line,
    Space,
    Hard,
    Open,
    Close,
    Indent,
    Dedent,
    Only,
    EndOnly,
    Suffix,
    Boundary,
    Unlimited,
    Limited,
}

/// `value` is the modes for conditional elements, the kind for groups, the count for line
/// breaks. `a` is a start or a group, `b` an end, or the columns of an indentation that is not one
/// level.
#[derive(Debug, Clone, Copy)]
pub(super) struct Element {
    pub(super) tag: Tag,
    pub(super) value: u8,
    pub(super) flags: u8,
    pub(super) a: u32,
    pub(super) b: u32,
    pub(super) before: u32,
}

pub(super) const FORCED: u8 = 1 << 3;
pub(super) const TARGET_FORCED: u8 = 1 << 4;
pub(super) const INEXACT: u8 = 1 << 5;
/// Holds something other than text and places to break.
pub(super) const MIXED: u8 = 1 << 6;
pub(super) const MODES: u8 = FLAT | BROKEN | HUG;

pub(super) mod kind {
    pub(crate) const PLAIN: u8 = 0;
    pub(crate) const HUGGING: u8 = 1;
    pub(crate) const TARGET: u8 = 2;
    pub(crate) const FLAT_IN_HUG: u8 = 3;
    pub(crate) const FILL: u8 = 4;
    pub(crate) const ITEM: u8 = 5;
    pub(crate) const SEPARATOR: u8 = 6;
    pub(crate) const CHAIN: u8 = 7;
    pub(crate) const WHOLE: u8 = 8;
    pub(crate) const WRAPPER: u8 = 9;
}

/// The columns that `? `, `: ` and `| ` take in front of what they introduce.
const MARK_WIDTH: u32 = 2;

/// A flat description of one statement's layout, reused between statements.
#[derive(Debug, Default)]
pub(crate) struct Doc {
    pub(super) elements: Vec<Element>,
    pub(super) scratch: Vec<u8>,
    pub(super) words: Vec<&'static str>,
    pub(super) open: Vec<u32>,
    pub(super) choices: Vec<(u32, u32)>,
    pub(super) width: u32,
    pub(super) has_suffix: bool,
    /// Whether every byte of the source is one column wide.
    is_ascii: bool,
}

impl Doc {
    pub(crate) fn start_file(&mut self, source: &[u8]) {
        self.is_ascii = source.is_ascii();
    }

    fn width_in(&self, source: &[u8], start: u32, end: u32) -> u32 {
        if self.is_ascii {
            end - start
        } else {
            display_width(&source[start as usize..end as usize]) as u32
        }
    }

    pub(crate) fn clear(&mut self) {
        self.elements.clear();
        self.scratch.clear();
        self.words.clear();
        self.open.clear();
        self.choices.clear();
        self.width = 0;
        self.has_suffix = false;
    }

    pub(super) fn width_of(&self, at: usize) -> usize {
        let after = self
            .elements
            .get(at + 1)
            .map_or(self.width, |next| next.before);
        after.saturating_sub(self.elements[at].before) as usize
    }

    fn mix(&mut self) {
        if let Some(&group) = self.open.last() {
            self.elements[group as usize].flags |= MIXED;
        }
    }

    #[inline]
    fn push(&mut self, tag: Tag, value: u8, a: u32, b: u32) {
        self.elements.push(Element {
            tag,
            value,
            flags: 0,
            a,
            b,
            before: self.width,
        });
    }

    /// Adds source text without a line break.
    #[inline]
    pub(crate) fn text(&mut self, source: &[u8], start: u32, end: u32) {
        let width = self.width_in(source, start, end);
        match self.elements.last_mut() {
            Some(last) if last.tag == Tag::Text && last.b == start => last.b = end,
            _ => self.push(Tag::Text, 0, start, end),
        }
        self.width = self.width.saturating_add(width);
    }

    /// Adds source text that may hold line breaks, each of which breaks every group around it.
    pub(crate) fn long_text(&mut self, source: &[u8], start: u32, end: u32) {
        if memchr(b'\n', &source[start as usize..end as usize]).is_none() {
            return self.text(source, start, end);
        }
        self.push(Tag::LongText, 0, start, end);
        self.mix();
        let first = first_line(&source[start as usize..end as usize]);
        self.width = self.width.saturating_add(display_width(first) as u32);
        self.break_parent();
    }

    /// Adds text that is part of the language. It joins the source text before it when the
    /// source already continues the same way.
    #[inline]
    pub(crate) fn word(&mut self, source: &[u8], text: &'static str) {
        self.width = self.width.saturating_add(text.len() as u32);
        if let Some(last) = self.elements.last_mut()
            && last.tag == Tag::Text
            && continues(&source[last.b as usize..], text.as_bytes())
        {
            last.b += text.len() as u32;
            return;
        }
        self.words.push(text);
        let index = self.words.len() as u32 - 1;
        self.width -= text.len() as u32;
        self.push(Tag::Word, 0, index, 0);
        self.width += text.len() as u32;
    }

    /// Adds text that `write` appends to a buffer, for text that is not in the source.
    pub(crate) fn scratch(&mut self, write: impl FnOnce(&mut Vec<u8>)) {
        let start = self.scratch.len();
        write(&mut self.scratch);
        self.push(Tag::Scratch, 0, start as u32, self.scratch.len() as u32);
        let width = display_width(&self.scratch[start..]) as u32;
        self.width = self.width.saturating_add(width);
    }

    /// Adds a place to break that is a space, or nothing, on one line.
    pub(crate) fn line(&mut self, space: bool, when: When) {
        let tag = if space { Tag::Space } else { Tag::Line };
        self.push(tag, when.modes, when.group, 0);
        self.width = self.width.saturating_add(u32::from(space));
        let is_broken = |group: &u32| self.elements[*group as usize].flags & FORCED != 0;
        if when.modes & BROKEN != 0
            && when.group == ENCLOSING
            && self.open.last().is_none_or(is_broken)
        {
            self.has_suffix = false;
        }
    }

    pub(crate) fn hard_line(&mut self, is_blank: bool) {
        self.push(Tag::Hard, 1 + u8::from(is_blank), 0, 0);
        self.mix();
        self.has_suffix = false;
        self.break_parent();
    }

    pub(crate) fn indent(&mut self, when: When) {
        self.push(Tag::Indent, when.modes, when.group, 0);
    }

    pub(crate) fn dedent(&mut self, when: When) {
        self.push(Tag::Dedent, when.modes, when.group, 0);
    }

    /// Moves the lines that follow by the width of a `? `, `: ` or `| `, whatever one level is.
    pub(crate) fn align(&mut self) {
        self.push(
            Tag::Indent,
            When::ALWAYS.modes,
            When::ALWAYS.group,
            MARK_WIDTH,
        );
    }

    pub(crate) fn end_align(&mut self) {
        self.push(
            Tag::Dedent,
            When::ALWAYS.modes,
            When::ALWAYS.group,
            MARK_WIDTH,
        );
    }

    /// Starts contents that appear only in some modes. `end_only` closes it.
    pub(crate) fn only(&mut self, when: When) {
        let at = self.elements.len() as u32;
        let shows_flat = when.modes & FLAT != 0;
        if when.group != ENCLOSING
            && !self.open.contains(&when.group)
            && let Some(&group) = self.open.last()
        {
            self.elements[group as usize].flags |= INEXACT;
        }
        self.push(Tag::Only, when.modes, when.group, 0);
        let restored = if shows_flat { u32::MAX } else { self.width };
        self.choices.push((at, restored));
    }

    pub(crate) fn end_only(&mut self) {
        let Some((at, restored)) = self.choices.pop() else {
            return;
        };
        let end = self.elements.len() as u32;
        self.elements[at as usize].b = end;
        self.push(Tag::EndOnly, 0, 0, 0);
        if restored != u32::MAX {
            self.width = restored;
        }
    }

    pub(crate) fn word_when(&mut self, text: &'static str, when: When) {
        self.only(when);
        self.words.push(text);
        self.push(Tag::Word, 0, self.words.len() as u32 - 1, 0);
        self.width = self.width.saturating_add(text.len() as u32);
        self.end_only();
    }

    /// Adds a comment that waits for the end of the line it is on.
    pub(crate) fn suffix(&mut self, start: u32, end: u32) {
        self.push(Tag::Suffix, 0, start, end);
        self.mix();
        self.has_suffix = true;
    }

    /// Whether a comment may still be waiting for the end of its line.
    pub(crate) fn has_suffix(&self) -> bool {
        self.has_suffix
    }

    /// Ends the line here if a comment is waiting for its end.
    pub(crate) fn boundary(&mut self) {
        self.push(Tag::Boundary, 0, 0, 0);
        self.mix();
    }

    pub(crate) fn unlimited(&mut self) {
        self.push(Tag::Unlimited, 0, 0, 0);
        self.mix();
    }

    pub(crate) fn limited(&mut self) {
        self.push(Tag::Limited, 0, 0, 0);
        self.mix();
    }

    pub(crate) fn break_parent(&mut self) {
        if let Some(&group) = self.open.last() {
            self.elements[group as usize].flags |= FORCED;
        }
    }

    pub(crate) fn open(&mut self, group: Group) -> Id {
        let id = self.elements.len() as u32;
        let (kind, outer) = match group {
            Group::Fits | Group::Broken => (kind::PLAIN, ENCLOSING),
            Group::Hugging => (kind::HUGGING, ENCLOSING),
            Group::Target => (kind::TARGET, ENCLOSING),
            Group::FlatInHug(id) => (kind::FLAT_IN_HUG, id.0),
            Group::Chain => (kind::CHAIN, ENCLOSING),
            Group::Whole => (kind::WHOLE, ENCLOSING),
            Group::Wrapper => (kind::WRAPPER, ENCLOSING),
            Group::Fill => (kind::FILL, ENCLOSING),
            Group::Item => (kind::ITEM, ENCLOSING),
            Group::Separator => (kind::SEPARATOR, ENCLOSING),
        };
        self.push(Tag::Open, kind, outer, 0);
        self.open.push(id);
        if group == Group::Broken {
            self.break_parent();
        }
        Id(id)
    }

    /// The group that `open` would start now.
    pub(crate) fn next_id(&self) -> Id {
        Id(self.elements.len() as u32)
    }

    pub(crate) fn close(&mut self) {
        let Some(id) = self.open.pop() else { return };
        let end = self.elements.len() as u32;
        self.push(Tag::Close, 0, id, 0);
        let group = &mut self.elements[id as usize];
        group.b = end;
        let (kind, flags, outer) = (group.value, group.flags, group.a);
        if kind == kind::FLAT_IN_HUG && flags & (FORCED | TARGET_FORCED) != 0 {
            self.elements[outer as usize].flags |= FORCED;
        }
        if let Some(&parent) = self.open.last() {
            let parent = &mut self.elements[parent as usize];
            parent.flags |= flags & (INEXACT | MIXED);
            if flags & (FORCED | TARGET_FORCED) != 0 {
                parent.flags |= MIXED;
                parent.flags |= if kind == kind::TARGET || parent.value == kind::CHAIN {
                    TARGET_FORCED
                } else {
                    FORCED
                };
            }
        }
    }

    /// Whether a group inside the chain has broken since the last call.
    pub(crate) fn take_inner_break(&mut self, id: Id) -> bool {
        let flags = &mut self.elements[id.0 as usize].flags;
        let is_broken = *flags & TARGET_FORCED != 0;
        *flags &= !TARGET_FORCED;
        is_broken
    }

    pub(crate) fn mark_inner_break(&mut self, id: Id) {
        self.elements[id.0 as usize].flags |= TARGET_FORCED;
    }

    /// Whether a group that is closed holds any place to break.
    pub(crate) fn can_break(&self, id: Id) -> bool {
        let end = self.elements[id.0 as usize].b;
        self.elements[id.0 as usize..end as usize]
            .iter()
            .any(|element| matches!(element.tag, Tag::Line | Tag::Space | Tag::Hard))
    }

    pub(crate) fn force(&mut self, id: Id) {
        self.elements[id.0 as usize].flags |= FORCED;
    }

    pub(crate) fn flat_width(&self, id: Id) -> usize {
        let group = self.elements[id.0 as usize];
        let end = self.elements[group.b as usize];
        end.before.saturating_sub(group.before) as usize
    }
}

fn first_line(bytes: &[u8]) -> &[u8] {
    &bytes[..memchr(b'\n', bytes).unwrap_or(bytes.len())]
}

/// `starts_with` for words that are mostly one or two bytes long.
#[inline]
fn continues(source: &[u8], text: &[u8]) -> bool {
    match text {
        [only] => source.first() == Some(only),
        [first, second] => source.starts_with(&[*first, *second]),
        _ => source.starts_with(text),
    }
}
