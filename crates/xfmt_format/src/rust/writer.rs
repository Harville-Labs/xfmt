use memchr::{memchr, memchr_iter, memrchr};
use xfmt_layout::display_width;

use super::{
    area::{Area, TooWide, Written},
    memory::Memory,
    token::{Comment, DROPPED, MULTILINE, RAW, SPACE, Token},
    tree::{FLAT, Id, Node, Shape, Tree, width},
    widths::Limits,
};

/// How close to the limit a line must be for the end of its chains to matter.
const CLOSE: usize = 12;

/// Writes the formatted text. Everything can be taken back to an earlier `Point`, which is how
/// one layout is compared with another.
pub(super) struct Writer<'a> {
    pub(super) source: &'a [u8],
    pub(super) tokens: &'a [Token],
    pub(super) comments: &'a [Comment],
    pub(super) tree: &'a Tree,
    pub(super) out: Vec<u8>,
    /// Where the last line starts in `out`.
    line: usize,
    /// How many comments have been written.
    pub(super) commented: u32,
    pub(super) is_ascii: bool,
    /// A chain may not be split over lines.
    pub(super) one_line_chain: bool,
    /// How much more work may go into trying layouts.
    pub(super) budget: usize,
    /// Comments before this index were written with the item they follow.
    pub(super) attached: u32,
    /// The runs of items that are not in the order of the source.
    pub(super) moved: Vec<(u32, u32, u32)>,
    pub(super) memory: Memory,
    /// The widest list of fields that a variant can have on one line.
    pub(super) variant_width: usize,
    pub(super) limits: Limits,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Point {
    pub(super) at: usize,
    line: usize,
    pub(super) commented: u32,
}

impl<'a> Writer<'a> {
    pub(super) fn new(
        source: &'a [u8],
        tokens: &'a [Token],
        comments: &'a [Comment],
        tree: &'a Tree,
        limits: Limits,
        out: Vec<u8>,
    ) -> Self {
        Self {
            source,
            tokens,
            comments,
            tree,
            out,
            line: 0,
            commented: 0,
            is_ascii: source.is_ascii(),
            one_line_chain: false,
            budget: source.len() * 64 + 100_000,
            attached: 0,
            moved: Vec::new(),
            memory: Memory::default(),
            variant_width: 0,
            limits,
        }
    }

    /// The widest line.
    pub(super) fn max_width(&self) -> usize {
        self.limits.page.line()
    }

    /// How far one level is indented.
    pub(super) fn step(&self) -> usize {
        self.limits.page.step()
    }

    /// A whole line at some indentation.
    pub(super) fn area(&self, indent: usize) -> Area {
        Area::line(self.limits.page, indent)
    }

    pub(super) fn token(&self, at: u32) -> Token {
        self.tokens[at as usize]
    }

    pub(super) fn text(&self, at: u32) -> &'a [u8] {
        self.token(at).text(self.source)
    }

    pub(super) fn tree_node(&self, id: Id) -> Node {
        self.tree.node(id)
    }

    pub(super) fn kids(&self, id: Id) -> &'a [Id] {
        self.tree.kids(id)
    }

    pub(super) fn point(&self) -> Point {
        Point {
            at: self.out.len(),
            line: self.line,
            commented: self.commented,
        }
    }

    pub(super) fn back(&mut self, point: Point) {
        self.budget = self.budget.saturating_sub(self.out.len() - point.at);
        self.out.truncate(point.at);
        self.line = point.line;
        self.commented = point.commented;
    }

    /// Runs `write`, and takes back what it wrote if it fails.
    pub(super) fn attempt(&mut self, write: impl FnOnce(&mut Self) -> Written) -> bool {
        let start = self.point();
        let is_written = write(self).is_ok();
        if !is_written {
            self.back(start);
        }
        is_written
    }

    /// Takes away everything after `point` and returns it.
    pub(super) fn cut(&mut self, point: Point) -> Piece {
        let piece = self.copy(point);
        self.back(point);
        piece
    }

    pub(super) fn paste(&mut self, piece: &Piece) {
        if let Some(line) = piece.line {
            self.line = self.out.len() + line;
        }
        self.out.extend_from_slice(&piece.text);
        self.commented += piece.commented;
    }

    pub(super) fn put(&mut self, text: &[u8]) {
        self.out.extend_from_slice(text);
    }

    /// Writes text that may span lines.
    pub(super) fn put_lines(&mut self, text: &[u8]) {
        if let Some(last) = memrchr(b'\n', text) {
            self.line = self.out.len() + last + 1;
        }
        self.out.extend_from_slice(text);
    }

    pub(super) fn new_line(&mut self, columns: usize) {
        self.out.push(b'\n');
        self.line = self.out.len();
        self.out.resize(self.line + columns, b' ');
    }

    pub(super) fn blank_line(&mut self) {
        self.out.push(b'\n');
    }

    /// Adds a blank line where the line ends at `at`.
    pub(super) fn insert_blank(&mut self, at: usize) {
        self.out.insert(at, b'\n');
        self.line += 1;
    }

    pub(super) fn is_multiline(&self, from: usize) -> bool {
        self.line > from
    }

    pub(super) fn columns(&self, text: &[u8]) -> usize {
        if self.is_ascii {
            text.len()
        } else {
            display_width(text)
        }
    }

    fn first_line(&self, from: usize) -> &[u8] {
        let text = &self.out[from..];
        if self.line > from {
            &text[..memchr(b'\n', text).unwrap_or(text.len())]
        } else {
            text
        }
    }

    pub(super) fn last_line(&self, from: usize) -> &[u8] {
        &self.out[from.max(self.line)..]
    }

    pub(super) fn first_width(&self, from: usize) -> usize {
        self.columns(self.first_line(from))
    }

    /// The width of the last line since `from`, with its indentation if it is not the first.
    pub(super) fn last_width(&self, from: usize) -> usize {
        self.columns(self.last_line(from))
    }

    pub(super) fn trimmed_last_width(&self, from: usize) -> usize {
        self.columns(self.last_line(from).trim_ascii_start())
    }

    /// The columns between the start of `area` and the cursor.
    pub(super) fn advance(&self, from: usize, area: Area) -> usize {
        if self.is_multiline(from) {
            self.last_width(from).saturating_sub(area.used())
        } else {
            self.last_width(from)
        }
    }

    pub(super) fn breaks(&self, from: usize) -> usize {
        if self.line > from {
            memchr_iter(b'\n', &self.out[from..]).count()
        } else {
            0
        }
    }

    pub(super) fn first_line_ends_with(&self, from: usize, byte: u8) -> bool {
        self.first_line(from).last() == Some(&byte)
    }

    /// Whether the last line holds nothing but closing brackets, so more code can follow it.
    pub(super) fn ends_in_closers(&self, from: usize) -> bool {
        let line = self.last_line(from);
        if line.ends_with(b"\"#") {
            return true;
        }
        line.iter().rev().all(|byte| {
            matches!(byte, b'(' | b')' | b']' | b'}' | b'?' | b'>') || byte.is_ascii_whitespace()
        })
    }

    pub(super) fn width(&self, first: u32, end: u32) -> usize {
        width(self.source, self.tokens, first, end)
    }

    pub(super) fn node_width(&self, node: Node) -> usize {
        self.width(node.first, node.end)
    }

    pub(super) fn fits(&self, node: Node, area: Area) -> bool {
        if !node.has(FLAT) {
            return false;
        }
        let width = self.node_width(node);
        let is_close = width <= area.width && width + CLOSE > area.width;
        width <= area.width && !(is_close && width + self.tries_width(node) > area.width)
    }

    /// The columns that rustfmt adds for each `?` at the end of a chain.
    fn tries_width(&self, node: Node) -> usize {
        let mut node = node;
        let mut width = 0;
        while let Some(&last) = self.tree.kids_of(node).last() {
            let last = self.tree_node(last);
            if node.shape == Shape::Chain && node.count > 1 {
                width += 2 * (node.end - last.end) as usize;
            }
            node = last;
        }
        width
    }

    /// Writes the tokens on one line.
    pub(super) fn flat(&mut self, first: u32, end: u32) {
        if first >= end {
            return;
        }
        let (head, last) = (self.token(first), self.token(end - 1));
        if head.misplaced == last.misplaced && !head.has(DROPPED) {
            self.put_part(head.start as usize, last.end as usize);
            return;
        }
        let mut is_first = true;
        for at in first..end {
            let token = self.token(at);
            if token.has(DROPPED) {
                continue;
            }
            if !is_first && token.has(RAW) {
                let from = self.token(at - 1).end as usize;
                self.put(&self.source[from..token.start as usize]);
            } else if !is_first && token.has(SPACE) {
                self.put(b" ");
            }
            is_first = false;
            self.put_part(token.start as usize, token.end as usize);
        }
    }

    /// Writes part of the source. A copy of a fixed size is much faster than one of any size.
    #[inline]
    fn put_part(&mut self, start: usize, end: usize) {
        const CHUNK: usize = 32;
        let rest = &self.source[start..];
        match rest.first_chunk::<CHUNK>() {
            Some(chunk) if end - start <= CHUNK => {
                let after = self.out.len() + end - start;
                self.out.extend_from_slice(chunk);
                self.out.truncate(after);
            }
            _ => self.out.extend_from_slice(&rest[..end - start]),
        }
    }

    pub(super) fn flat_node(&mut self, node: Node) {
        self.flat(node.first, node.end);
    }

    /// Writes one token as it is.
    pub(super) fn token_text(&mut self, at: u32) {
        let text = self.text(at);
        if self.token(at).has(MULTILINE) {
            self.put_lines(text)
        } else {
            self.put(text)
        }
    }

    /// Writes the tokens the way the source has them, comments included.
    pub(super) fn verbatim(&mut self, first: u32, end: u32) {
        let (head, last) = (self.token(first), self.token(end - 1));
        self.put_lines(&self.source[head.start as usize..last.end as usize]);
        self.commented += last.comments - head.comments;
    }

    /// How many comments there are after the first token of the range and before the last.
    pub(super) fn comments_within(&self, first: u32, end: u32) -> u32 {
        self.token(end - 1).comments - self.token(first).comments
    }

    /// The comments right before a token.
    pub(super) fn comments_before(&self, at: u32) -> &'a [Comment] {
        let from = at.checked_sub(1).map_or(0, |at| self.token(at).comments);
        &self.comments[from as usize..self.token(at).comments as usize]
    }

    /// The comments right before a token that have not been written yet.
    pub(super) fn unwritten_comments(&self, at: u32) -> &'a [Comment] {
        let end = self.token(at).comments;
        let from = self.comment_index(at).max(self.attached).min(end);
        &self.comments[from as usize..end as usize]
    }

    pub(super) fn line_start(&self) -> usize {
        self.line
    }

    pub(super) fn copy(&self, point: Point) -> Piece {
        Piece {
            text: self.out[point.at..].to_vec(),
            line: (self.line > point.at).then(|| self.line - point.at),
            commented: self.commented - point.commented,
        }
    }

    /// Writes a whole file.
    pub(super) fn file(&mut self, root: Id) {
        let mut items = self.kids(root);
        let end = self.tree_node(root).end;
        let mut opens = true;
        if let Some(&first) = items.first()
            && self.tree_node(first).shape == Shape::InnerAttributes
        {
            let node = self.tree_node(first);
            if self.is_skipped(node.first, node.end) {
                self.put(self.source);
                return;
            }
            self.lead(node.first, 0, true);
            if self.attribute_lines(node.first, node.end, 0).is_err() {
                self.verbatim(node.first, node.end);
            }
            items = &items[1..];
            opens = false;
        }
        self.items(items, 0, opens);
        self.comments_in_lines(self.unwritten_comments(end), 0, items.is_empty() && opens);
        if !self.out.is_empty() {
            self.new_line(0);
        }
    }

    /// Fails when so many layouts have been tried that only a hostile file can be the cause.
    pub(super) fn spend(&mut self, work: usize) -> Written {
        self.budget = self.budget.checked_sub(work).ok_or(TooWide)?;
        Ok(())
    }
}

/// Text that was taken away and may be put back.
pub(super) struct Piece {
    pub(super) text: Vec<u8>,
    line: Option<usize>,
    commented: u32,
}

impl Piece {
    pub(super) fn is_multiline(&self) -> bool {
        self.line.is_some()
    }
}
