use memchr::memchr_iter;
use xfmt_layout::{Breaks, Doc, Group, GroupId, Text, display_width};

use super::{
    node::{NONE, Node, Shape, Tree},
    token::{Comment, Kind, MULTILINE, TRIPLE, Token},
};
use crate::Style;

/// Which brackets, if any, let an expression span lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Level {
    /// None. A line break here would end the statement.
    Statement,
    /// None, but brackets inside can break without breaking the group.
    Inside(GroupId),
    /// The group adds parentheses if it has to break.
    Optional(GroupId),
    Brackets,
}

/// Writes a unit's expressions into a document. Tokens and comments are consumed in order,
/// so nothing can be dropped, repeated or moved past its neighbours unnoticed.
pub(super) struct Layout<'a> {
    pub(super) source: &'a [u8],
    pub(super) tokens: &'a [Token],
    pub(super) comments: &'a [Comment],
    pub(super) next_comment: usize,
    pub(super) tree: &'a Tree,
    pub(super) doc: &'a mut Doc,
    pub(super) level: Level,
    pub(super) style: Style,
    pub(super) stack: Vec<u32>,
}

impl Layout<'_> {
    pub(super) fn token(&mut self, at: usize) {
        self.comments_before(at);
        self.text(at);
    }

    pub(super) fn text(&mut self, at: usize) {
        let token = self.tokens[at];
        if token.has(MULTILINE) {
            self.doc.long_text(self.source, token.text());
        } else {
            self.doc.text(token.text(), token.width as usize);
        }
    }

    pub(super) fn spaced_token(&mut self, at: usize) {
        if self.tokens[at].space {
            self.doc.space();
        }
        self.token(at);
    }

    pub(super) fn has_comment_before(&self, at: usize) -> bool {
        self.comments
            .get(self.next_comment)
            .is_some_and(|comment| comment.before as usize <= at)
    }

    pub(super) fn has_own_line_comment_before(&self, at: usize) -> bool {
        self.comments[self.next_comment..]
            .iter()
            .take_while(|comment| comment.before as usize <= at)
            .any(|comment| comment.own_line)
    }

    pub(super) fn has_comment_between(&self, first: usize, last: usize) -> bool {
        let from = self
            .comments
            .partition_point(|comment| comment.before as usize <= first);
        self.comments
            .get(from)
            .is_some_and(|comment| comment.before as usize <= last)
    }

    pub(super) fn has_own_line_comment_between(&self, first: usize, last: usize) -> bool {
        let from = self
            .comments
            .partition_point(|comment| comment.before as usize <= first);
        self.comments[from..]
            .iter()
            .take_while(|comment| comment.before as usize <= last)
            .any(|comment| comment.own_line)
    }

    /// Writes the comments that sit before a token: on lines of their own when the document is
    /// at the start of a line, and otherwise at the end of the current line.
    pub(super) fn comments_before(&mut self, at: usize) {
        while self.has_comment_before(at) {
            let comment = self.comments[self.next_comment];
            if comment.own_line && self.doc.is_at_line_start() {
                let (text, width) = comment_text(self.source, comment, self.doc);
                self.next_comment += 1;
                self.doc.text(text, width);
                self.doc.hard_line();
            } else {
                self.end_of_line_comment();
            }
        }
    }

    pub(super) fn end_of_line_comments(&mut self, at: usize) {
        while self.has_comment_before(at) && !self.comments[self.next_comment].own_line {
            self.end_of_line_comment();
        }
    }

    /// Writes end-of-line comments without breaking the group they are in.
    pub(super) fn end_of_line_comments_inside(&mut self, at: usize) {
        while self.has_comment_before(at) && !self.comments[self.next_comment].own_line {
            self.suffix_comment();
        }
    }

    fn end_of_line_comment(&mut self) {
        self.suffix_comment();
        self.doc.break_parent();
    }

    fn suffix_comment(&mut self) {
        let comment = self.comments[self.next_comment];
        let (text, width) = comment_text(self.source, comment, self.doc);
        self.next_comment += 1;
        let reserved = reserved_width(self.doc.bytes(self.source, text), width);
        self.doc.suffix(text, reserved);
    }

    /// Writes comments that come after the last item in brackets, each on its own line.
    pub(super) fn closing_comments(&mut self, at: usize) {
        self.end_of_line_comments(at);
        while self.has_comment_before(at) {
            let comment = self.comments[self.next_comment];
            let (text, width) = comment_text(self.source, comment, self.doc);
            self.next_comment += 1;
            self.doc.hard_line();
            self.doc.text(text, width);
        }
    }

    pub(super) fn line(&mut self, space: bool) {
        match self.level {
            Level::Statement | Level::Inside(_) if space => self.doc.space(),
            Level::Statement | Level::Inside(_) => {}
            Level::Optional(group) => self.doc.line(space, Breaks::OnlyInside(group)),
            Level::Brackets => self.doc.line(space, Breaks::WithGroup),
        }
    }

    /// Groups operands so that they break together, where line breaks are allowed at all.
    pub(super) fn open_operands(&mut self) -> bool {
        match self.level {
            Level::Statement | Level::Inside(_) => return false,
            Level::Optional(group) => self.doc.open(Group::OnlyInside(group)),
            Level::Brackets => self.doc.open(Group::Fits),
        };
        true
    }

    pub(super) fn close_if(&mut self, opened: bool) {
        if opened {
            self.doc.close();
        }
    }

    pub(super) fn open_brackets(&mut self) -> GroupId {
        let group = match self.level {
            Level::Optional(group) | Level::Inside(group) => Group::Independent(group),
            Level::Statement | Level::Brackets => Group::Fits,
        };
        self.doc.open(group)
    }

    pub(super) fn brackets(&mut self, open: usize, close: usize, body: impl FnOnce(&mut Self)) {
        self.token(open);
        self.after_open(open, close, body);
    }

    /// Writes everything after an opening bracket, which is already in the document.
    pub(super) fn after_open(&mut self, open: usize, close: usize, body: impl FnOnce(&mut Self)) {
        self.open_brackets();
        self.inside(open, close, body);
        self.doc.close();
    }

    /// Writes what is between two brackets and the closing one, in a group that is already
    /// open.
    pub(super) fn inside(&mut self, open: usize, close: usize, body: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.level, Level::Brackets);
        self.end_of_line_comments(open + 1);
        self.doc.indent(Breaks::WithGroup);
        self.doc.line(false, Breaks::WithGroup);
        body(self);
        self.closing_comments(close);
        self.doc.dedent(Breaks::WithGroup);
        self.doc.line(false, Breaks::WithGroup);
        self.level = outer;
        self.text(close);
    }

    /// Whether line breaks between operands would end the statement.
    pub(super) fn is_unbreakable(&self) -> bool {
        matches!(self.level, Level::Statement | Level::Inside(_))
    }

    /// The first token of an expression, with any parentheses around it.
    pub(super) fn start(&self, node: Node) -> usize {
        if node.paren == NONE {
            node.first as usize
        } else {
            node.paren as usize
        }
    }

    /// The first token after an expression and any parentheses around it.
    pub(super) fn after(&self, node: Node) -> usize {
        if node.paren == NONE {
            node.last as usize + 1
        } else {
            self.tokens[node.paren as usize].pair as usize + 1
        }
    }

    pub(super) fn kind(&self, at: usize) -> Kind {
        self.tokens.get(at).map_or(Kind::End, |token| token.kind)
    }

    /// Writes items with a comma after each, one per line when their group breaks.
    pub(super) fn items(&mut self, first: u32) {
        let mut id = first;
        while id != NONE {
            let node = self.tree.get(id);
            self.expression(id);
            let comma = self.after(node);
            if node.next != NONE {
                self.token(comma);
                self.end_of_line_comments(comma + 1);
                self.doc.line(true, Breaks::WithGroup);
            } else if self.kind(comma) == Kind::Comma {
                self.comments_before(comma);
                self.doc.if_broken(b',');
                self.doc.break_parent();
                self.end_of_line_comments(comma + 1);
            } else if id != first || node.shape == Shape::Parameter {
                self.doc.if_broken(b',');
            }
            if node.next == NONE && self.kind(self.after(node)).closes() {
                self.end_of_line_comments(self.after(node));
            }
            id = node.next;
        }
    }

    pub(super) fn is_multiline_string(&self, node: Node) -> bool {
        node.shape == Shape::String
            && node.first == node.last
            && self.tokens[node.first as usize].has(MULTILINE)
            && self.tokens[node.first as usize].has(TRIPLE)
    }
}

/// Returns the comment's text with the usual space after `#`.
pub(super) fn comment_text(source: &[u8], comment: Comment, doc: &mut Doc) -> (Text, usize) {
    let bytes = &source[comment.start as usize..comment.end as usize];
    let needs_space = bytes
        .get(1)
        .is_some_and(|byte| !matches!(byte, b' ' | b'#' | b'!' | b':' | b'\'' | b'|'));
    let text = if needs_space {
        let out = doc.scratch();
        let start = out.len() as u32;
        out.extend_from_slice(b"# ");
        let rest = bytes[1..]
            .strip_prefix("\u{a0}".as_bytes())
            .unwrap_or(&bytes[1..]);
        out.extend_from_slice(rest);
        Text {
            origin: xfmt_layout::Origin::Scratch,
            start,
            end: out.len() as u32,
        }
    } else {
        Text {
            origin: xfmt_layout::Origin::Source,
            start: comment.start,
            end: comment.end,
        }
    };
    let width = display_width(doc.bytes(source, text));
    (text, width)
}

/// Returns the columns a trailing comment takes from the line, up to any instruction to a tool.
pub(super) fn reserved_width(comment: &[u8], width: usize) -> usize {
    let pragma = memchr_iter(b'#', comment).find(|&at| is_pragma(&comment[at..]));
    match pragma {
        Some(0) => 0,
        Some(at) => display_width(comment[..at].trim_ascii_end()) + 2,
        None => width + 2,
    }
}

/// Whether a comment is an instruction to a tool, which must not push code onto more lines.
fn is_pragma(comment: &[u8]) -> bool {
    let text = comment[1..].trim_ascii_start();
    let starts = |word: &[u8]| {
        text.get(..word.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(word))
    };
    if starts(b"noqa") || starts(b"nosec") {
        return true;
    }
    [
        b"isort:".as_slice(),
        b"type:",
        b"pyright:",
        b"pylint:",
        b"pyrefly:",
        b"flake8:",
        b"ruff:",
        b"ty:",
    ]
    .iter()
    .any(|pragma| text.starts_with(pragma))
}
