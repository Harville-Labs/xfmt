mod arguments;
mod array;
mod arrow;
mod assignment;
mod binary;
mod call;
mod chain;
mod class;
mod comments;
mod conditional;
mod expression;
mod function;
mod jsx;
mod jsx_children;
mod literal;
mod member;
mod module;
mod object;
mod parentheses;
mod simple;
mod statement;
mod template;
mod types;
mod union;

use xfmt_syntax::Dialect;

pub(crate) use self::literal::normalize_number;

use super::{
    layout::{Doc, Group, Id, Printer, When},
    node::{Kind, NONE, Node, Tree},
    token::{Comment, Kind as Token},
};
use crate::Style;

pub(crate) const WIDTH: usize = 100;

/// What an arrow function needs to know about the place it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Elsewhere,
    /// The argument that breaks alone when the named group hugs it.
    Hugged(Id),
    /// The right side of an assignment.
    Assigned {
        breaks_chain: bool,
    },
}

/// Turns a tree into documents, one top-level statement at a time.
pub(crate) struct Writer<'a> {
    pub(crate) source: &'a [u8],
    pub(crate) tree: &'a Tree,
    pub(crate) comments: &'a [Comment],
    pub(crate) doc: &'a mut Doc,
    pub(crate) style: Style,
    next_comment: usize,
    next_comment_start: u32,
    path: Vec<u32>,
    place: Place,
    /// The object, function or class at the start of a statement, which needs parentheses there.
    wrapped_head: u32,
    is_test_argument: bool,
    /// Whether the file is JavaScript, not TypeScript.
    is_script: bool,
    has_jsx: bool,
    /// Whether a comment already moved the type being written to its own line.
    was_commented: bool,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(
        source: &'a [u8],
        tree: &'a Tree,
        comments: &'a [Comment],
        doc: &'a mut Doc,
        style: Style,
        dialect: Dialect,
    ) -> Self {
        Self {
            source,
            tree,
            comments,
            doc,
            style,
            next_comment: 0,
            next_comment_start: comments.first().map_or(NONE, |comment| comment.start),
            path: Vec::new(),
            place: Place::Elsewhere,
            wrapped_head: NONE,
            is_test_argument: false,
            is_script: dialect == Dialect::JavaScript,
            has_jsx: dialect == Dialect::Tsx,
            was_commented: false,
        }
    }

    #[inline]
    fn get(&self, id: u32) -> Node {
        *self.tree.get(id)
    }

    fn kind(&self, id: u32) -> Option<Kind> {
        self.tree.kind(id)
    }

    fn is(&self, id: u32, kind: Kind) -> bool {
        self.tree.is(id, kind)
    }

    fn slice(&self, start: u32, end: u32) -> &'a [u8] {
        &self.source[start as usize..end as usize]
    }

    fn text_of(&self, id: u32) -> &'a [u8] {
        let node = self.tree.get(id);
        self.slice(node.start, node.end)
    }

    #[inline]
    fn word(&mut self, text: &'static str) {
        self.doc.word(self.source, text);
    }

    fn token(&mut self, token: Token) {
        self.word(token.text());
    }

    /// Writes the node's source as it is.
    fn verbatim(&mut self, id: u32) {
        let node = self.tree.get(id);
        self.doc.text(self.source, node.start, node.end);
    }

    /// The node around the one being written. `0` is the closest.
    fn ancestor(&self, distance: usize) -> Option<(u32, Node)> {
        let index = self.path.len().checked_sub(distance + 2)?;
        let id = self.path[index];
        Some((id, self.get(id)))
    }

    fn parent_kind(&self) -> Option<Kind> {
        self.ancestor(0).map(|(_, node)| node.kind)
    }

    /// Writes `contents` between brackets, indented on lines of their own once the group breaks.
    fn bracketed(&mut self, when: When, contents: impl FnOnce(&mut Self)) {
        self.doc.indent(when);
        self.doc.line(false, when);
        contents(self);
        self.doc.dedent(when);
        self.doc.line(false, when);
    }

    fn group(&mut self, group: Group, contents: impl FnOnce(&mut Self)) -> Id {
        let id = self.doc.open(group);
        contents(self);
        self.doc.close();
        id
    }

    fn indented(&mut self, contents: impl FnOnce(&mut Self)) {
        self.doc.indent(When::ALWAYS);
        contents(self);
        self.doc.dedent(When::ALWAYS);
    }

    /// Whether the source has an empty line right before `start`.
    fn is_blank_before(&self, start: u32) -> bool {
        let mut newlines = 0;
        for &byte in self.source[..start as usize].iter().rev() {
            match byte {
                b'\n' => newlines += 1,
                b' ' | b'\t' | b'\r' => {}
                b';' if newlines == 0 => {}
                _ => break,
            }
            if newlines > 1 {
                return true;
            }
        }
        false
    }

    fn has_newline(&self, start: u32, end: u32) -> bool {
        start < end && memchr::memchr(b'\n', self.slice(start, end)).is_some()
    }
}

/// Writes the statements of a file or of a slice of one, starting at `first`.
pub(crate) fn write_statements(
    writer: &mut Writer,
    printer: &mut Printer,
    first: u32,
    indent: usize,
    out: &mut Vec<u8>,
) {
    let end = writer.source.len() as u32;
    let mut at = first;
    while at != NONE {
        let node = *writer.tree.get(at);
        let next = writer
            .tree
            .nodes
            .get(node.next as usize)
            .map(|next| next.start);
        writer.doc.clear();
        writer.top_level_statement(at, &node, next.unwrap_or(end));
        printer.print(writer.doc, writer.source, indent, out);
        out.push(b'\n');
        if let Some(next) = next
            && writer.is_blank_before(writer.next_position(next))
        {
            out.push(b'\n');
        }
        at = node.next;
    }
    if writer.has_comment_before(end) {
        if first != NONE && writer.is_blank_before(writer.next_position(end)) {
            out.push(b'\n');
        }
        writer.doc.clear();
        writer.dangling(end);
        printer.print(writer.doc, writer.source, indent, out);
        out.push(b'\n');
    }
}
