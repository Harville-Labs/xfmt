use std::ops::Range;

use memchr::memmem;
use xfmt_syntax::{Attribute, Markup, Node, NodeKind};

use super::{
    svelte::Flow,
    text::{is_blank, is_space, newlines, space_after, space_before, trimmed},
};
use crate::{
    Style, Unformattable, css,
    typescript::{Doc, Form, Fragments, Group, Kind, Manner, When},
};

/// How many elements and blocks can hold each other.
const MAX_DEPTH: usize = 200;
const OFF_MARKERS: [&[u8]; 2] = [b"prettier-ignore", b"biome-ignore format"];
const OFF_START: &[u8] = b"prettier-ignore-start";
const OFF_END: &[u8] = b"prettier-ignore-end";

/// What becomes of the space in some markup on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Space {
    /// The browser joins it into one.
    Joined,
    /// It shows where it is part of a text, because of a style such as `white-space: pre-wrap`.
    Styled,
    /// All of it shows, as in `<pre>`.
    Exact,
}

/// Turns markup into a document. Both frameworks share it.
pub(super) struct Layout<'a> {
    pub(super) source: &'a [u8],
    /// Text loses the space at its ends here once that is written in another way.
    pub(super) markup: Markup,
    pub(super) doc: &'a mut Doc,
    pub(super) fragments: &'a mut Fragments,
    pub(super) sheet: &'a mut css::Document,
    pub(super) style: Style,
    pub(super) space: Space,
    /// The elements, and the classes after a `.`, that keep their space because of the styles.
    pub(super) keeping_names: &'a [Vec<u8>],
    pub(super) flow: &'a Flow,
    pub(super) depth: usize,
    pub(super) fault: Option<Unformattable>,
}

impl<'a> Layout<'a> {
    pub(super) fn node(&self, id: u32) -> &Node {
        &self.markup.nodes[id as usize]
    }

    pub(super) fn text_of(&self, id: u32) -> &'a [u8] {
        let node = self.node(id);
        &self.source[node.start..node.end]
    }

    pub(super) fn slice(&self, range: &Range<usize>) -> &'a [u8] {
        &self.source[range.clone()]
    }

    pub(super) fn name_of(&self, id: u32) -> &'a [u8] {
        self.slice(&self.node(id).name)
    }

    pub(super) fn attributes_of(&self, id: u32) -> Vec<Attribute> {
        self.markup.attributes_of(self.node(id)).to_vec()
    }

    pub(super) fn is(&self, id: u32, kind: NodeKind) -> bool {
        self.markup.get(id).is_some_and(|node| node.kind == kind)
    }

    pub(super) fn is_blank_text(&self, id: u32) -> bool {
        self.is(id, NodeKind::Text) && is_blank(self.text_of(id))
    }

    pub(super) fn starts_with_space(&self, id: u32) -> bool {
        self.is(id, NodeKind::Text) && self.text_of(id).first().copied().is_some_and(is_space)
    }

    pub(super) fn ends_with_space(&self, id: u32) -> bool {
        self.is(id, NodeKind::Text) && self.text_of(id).last().copied().is_some_and(is_space)
    }

    pub(super) fn trim_start(&mut self, id: u32) {
        if self.is(id, NodeKind::Text) {
            let space = space_before(self.text_of(id));
            self.markup.nodes[id as usize].start += space;
        }
    }

    pub(super) fn trim_end(&mut self, id: u32) {
        if self.is(id, NodeKind::Text) {
            let space = space_after(self.text_of(id));
            self.markup.nodes[id as usize].end -= space;
        }
    }

    pub(super) fn word(&mut self, text: &'static str) {
        self.doc.word(self.source, text);
    }

    /// Writes text as it is in the source.
    pub(super) fn copy(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.doc
                .long_text(self.source, range.start as u32, range.end as u32);
        }
    }

    pub(super) fn line(&mut self) {
        self.doc.line(true, When::ALWAYS);
    }

    pub(super) fn soft_line(&mut self) {
        self.doc.line(false, When::ALWAYS);
    }

    pub(super) fn group(&mut self, group: Group, contents: impl FnOnce(&mut Self)) {
        self.doc.open(group);
        contents(self);
        self.doc.close();
    }

    pub(super) fn indented(&mut self, contents: impl FnOnce(&mut Self)) {
        self.doc.indent(When::ALWAYS);
        contents(self);
        self.doc.dedent(When::ALWAYS);
    }

    pub(super) fn dedented(&mut self, contents: impl FnOnce(&mut Self)) {
        self.doc.dedent(When::ALWAYS);
        contents(self);
        self.doc.indent(When::ALWAYS);
    }

    /// Writes `contents` where more of the space may show.
    pub(super) fn with_space(&mut self, space: Space, contents: impl FnOnce(&mut Self)) {
        let outer = self.space;
        self.space = outer.max(space);
        contents(self);
        self.space = outer;
    }

    /// Writes something that can hold itself again, unless it does so too often.
    pub(super) fn nested(&mut self, start: usize, contents: impl FnOnce(&mut Self)) {
        if self.enter(start) {
            contents(self);
            self.leave();
        }
    }

    /// Starts something that can hold itself again. Returns whether it may go that deep.
    pub(super) fn enter(&mut self, start: usize) -> bool {
        if self.depth == MAX_DEPTH {
            self.fault.get_or_insert(Unformattable {
                offset: start,
                reason: "this markup is nested too deeply",
            });
            return false;
        }
        self.depth += 1;
        true
    }

    pub(super) fn leave(&mut self) {
        self.depth -= 1;
    }

    /// Writes a piece of code, or copies it if it isn't understood.
    pub(super) fn code(&mut self, range: Range<usize>, form: Form, quote: u8) -> Option<Kind> {
        self.code_in_manner(
            range,
            Manner {
                form,
                quote,
                is_flat: false,
            },
        )
    }

    /// Writes code that stays on the line it is on.
    pub(super) fn flat_code(&mut self, range: Range<usize>, form: Form) -> Option<Kind> {
        self.code_in_manner(
            range,
            Manner {
                form,
                quote: b'"',
                is_flat: true,
            },
        )
    }

    fn code_in_manner(&mut self, range: Range<usize>, manner: Manner) -> Option<Kind> {
        let code = trimmed(self.source, range.clone());
        let kind = self.known_code(code.clone(), manner);
        if kind.is_none() {
            let last_line = self.slice(&code).rsplit(|&byte| byte == b'\n').next();
            let may_end_in_comment =
                last_line.is_some_and(|line| memmem::find(line, b"//").is_some());
            let end = if may_end_in_comment {
                range.end
            } else {
                code.end
            };
            self.copy(code.start..end);
        }
        kind
    }

    /// Writes a piece of code only if it is understood.
    pub(super) fn known_code(&mut self, code: Range<usize>, manner: Manner) -> Option<Kind> {
        self.fragments
            .write(self.source, code, manner, self.style, self.doc)
    }

    /// Whether the node after this comment keeps its layout.
    pub(super) fn is_off_marker(&self, id: u32) -> bool {
        self.is(id, NodeKind::Comment) && switches_off(self.text_of(id))
    }

    pub(super) fn starts_off(&self, id: u32) -> bool {
        self.is(id, NodeKind::Comment) && self.comment(id) == OFF_START
    }

    pub(super) fn ends_off(&self, id: u32) -> bool {
        self.is(id, NodeKind::Comment) && self.comment(id) == OFF_END
    }

    fn comment(&self, id: u32) -> &'a [u8] {
        comment_text(self.text_of(id))
    }

    /// Writes the space between two nodes, and an empty line if there was one.
    pub(super) fn space(&mut self, text: &[u8]) {
        match newlines(text) {
            0 if text.is_empty() => {}
            0 => self.line(),
            count => self.doc.hard_line(count > 1),
        }
    }
}

/// What a comment says, without its marks.
pub(super) fn comment_text(comment: &[u8]) -> &[u8] {
    comment[b"<!--".len()..comment.len() - b"-->".len()].trim_ascii()
}

/// Whether a comment keeps the layout of the node after it.
pub(super) fn switches_off(comment: &[u8]) -> bool {
    let text = comment_text(comment);
    let is_marker = |marker: &&[u8]| text.strip_prefix(*marker).is_some_and(ends_marker);
    OFF_MARKERS.iter().any(is_marker)
}

fn ends_marker(rest: &[u8]) -> bool {
    rest.first()
        .is_none_or(|&byte| is_space(byte) || byte == b':')
}
