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
mod control;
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

use std::ops::Range;

use xfmt_syntax::Dialect;

use self::binary::Operand;
pub(crate) use self::literal::normalize_number;

use super::{
    Setting,
    layout::{Doc, Group, Id, When},
    node::{Kind, NONE, Node, Tree},
    parse::Form,
    token::{Comment, Kind as Token},
};
use crate::{Style, Widths};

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
    widths: Widths,
    pub(crate) next_comment: usize,
    next_comment_start: u32,
    path: Vec<u32>,
    /// How many nodes hold the one being written, and where they were too many.
    depth: u32,
    pub(crate) too_deep_at: Option<u32>,
    /// The links of the chains being written, and the groups that they break into.
    links: Vec<u32>,
    link_groups: Vec<Range<usize>>,
    /// The operands of the operator chains being written.
    operands: Vec<Operand>,
    place: Place,
    /// The object, function or class at the start of a statement, which needs parentheses there.
    wrapped_head: u32,
    is_test_argument: bool,
    /// Whether the code stands on lines of its own, which are indented already.
    is_alone: bool,
    /// Whether the file is JavaScript, not TypeScript.
    is_script: bool,
    has_jsx: bool,
    /// The quote that strings get when they hold none.
    pub(crate) quote: u8,
    /// Whether a comment already moved the type being written to its own line.
    was_commented: bool,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(
        source: &'a [u8],
        tree: &'a Tree,
        comments: &'a [Comment],
        doc: &'a mut Doc,
        setting: Setting,
    ) -> Self {
        doc.start_file(source);
        Self::embedded(source, tree, comments, doc, setting)
    }

    /// Returns a writer for a piece of a file, whose document has started already.
    pub(crate) fn embedded(
        source: &'a [u8],
        tree: &'a Tree,
        comments: &'a [Comment],
        doc: &'a mut Doc,
        setting: Setting,
    ) -> Self {
        let dialect = setting.dialect;
        Self {
            source,
            tree,
            comments,
            doc,
            style: setting.style,
            widths: setting.widths(),
            next_comment: 0,
            next_comment_start: comments.first().map_or(NONE, |comment| comment.start),
            path: Vec::new(),
            depth: 0,
            too_deep_at: None,
            links: Vec::new(),
            link_groups: Vec::new(),
            operands: Vec::new(),
            place: Place::Elsewhere,
            wrapped_head: NONE,
            is_test_argument: false,
            is_alone: false,
            is_script: dialect == Dialect::JavaScript,
            has_jsx: dialect == Dialect::Tsx,
            quote: b'"',
            was_commented: false,
        }
    }

    /// Writes code that is not a statement.
    pub(crate) fn fragment(&mut self, id: u32, form: Form) {
        match form {
            Form::Parameters | Form::TypeParameters => return self.comma_list(self.get(id).a),
            Form::Statements => return self.bare_statements(self.get(id)),
            _ => {}
        }
        self.is_alone = form == Form::Action;
        let needs_parentheses = match self.kind(id) {
            Some(Kind::Sequence) => form != Form::Expressions,
            Some(Kind::Assignment) => form == Form::Expression,
            _ => false,
        };
        if needs_parentheses {
            self.wrapped_head = id;
        }
        self.node(id);
    }

    fn bare_statements(&mut self, block: &Node) {
        let only = self.get(block.a);
        if only.kind == Kind::ExpressionStatement && only.next == NONE {
            return self.node(only.a);
        }
        self.statements(block.a, block.end);
    }

    #[inline]
    fn get(&self, id: u32) -> &'a Node {
        self.tree.get(id)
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
    fn ancestor(&self, distance: usize) -> Option<(u32, &'a Node)> {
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

    fn aligned(&mut self, contents: impl FnOnce(&mut Self)) {
        self.doc.align();
        contents(self);
        self.doc.end_align();
    }

    /// Whether the source has an empty line right before `start`.
    pub(crate) fn is_blank_before(&self, start: u32) -> bool {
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
