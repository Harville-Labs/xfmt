use super::{
    USUAL_INDENT,
    align::{self, Comments},
    arithmetic,
    level::Levels,
    token::{Kind, Token},
};
use crate::{Style, Widths};

/// The text written so far, and what the end of its last line depends on.
pub(super) struct Page<'a> {
    source: &'a [u8],
    tokens: &'a [Token],
    out: &'a mut Vec<u8>,
    pub(super) levels: Levels,
    comments: Comments,
    widths: Widths,
    /// The number of the line being written.
    pub(super) line: usize,
    line_start: usize,
    /// Something ends only with the line, such as a comment.
    pub(super) must_break: bool,
    /// How many here-documents the line announces.
    heredocs: usize,
    next_body: usize,
}

impl<'a> Page<'a> {
    pub(super) fn new(
        source: &'a [u8],
        tokens: &'a [Token],
        out: &'a mut Vec<u8>,
        style: Style,
    ) -> Self {
        out.clear();
        out.reserve(source.len() + source.len() / 16);
        Self {
            source,
            tokens,
            out,
            levels: Levels::default(),
            comments: Comments::default(),
            widths: style.widths(USUAL_INDENT),
            line: 0,
            line_start: 0,
            must_break: false,
            heredocs: 0,
            next_body: 0,
        }
    }

    pub(super) fn finish(mut self) {
        if self.heredocs > 0 {
            self.bodies(0);
        }
        self.comments.finish(self.out);
        if !self.out.is_empty() {
            self.out.push(b'\n');
        }
    }

    pub(super) fn push(&mut self, text: &[u8]) {
        self.out.extend_from_slice(text);
    }

    pub(super) fn trailing_comment(&mut self, token: &Token) {
        self.comments.add(self.out, self.line_start, self.line);
        self.text(token);
        self.must_break = true;
    }

    pub(super) fn has_heredocs(&self) -> bool {
        self.heredocs > 0
    }

    /// Writes a here-document unless an earlier line break already did.
    pub(super) fn body(&mut self, index: usize) {
        if self.next_body <= index {
            self.bodies(index);
        }
    }

    /// Writes the here-documents that the line announced, the first of which comes after `index`.
    pub(super) fn bodies(&mut self, index: usize) {
        let mut at = self.next_body.max(index);
        while self.heredocs > 0 && at < self.tokens.len() {
            if self.tokens[at].kind == Kind::HeredocBody {
                self.comments.finish(self.out);
                self.out.push(b'\n');
                self.line += 1;
                self.line_start = self.out.len();
                self.text(&self.tokens[at]);
                self.heredocs -= 1;
                self.must_break = true;
            }
            at += 1;
        }
        self.heredocs = 0;
        self.next_body = at;
    }

    pub(super) fn new_line(&mut self, has_blank_line: bool) {
        if self.heredocs > 0 {
            self.bodies(0);
        }
        self.must_break = false;
        if has_blank_line || self.levels.is_changed() {
            self.comments.finish(self.out);
        } else {
            self.comments.end_line(self.out, self.line);
        }
        if !self.out.is_empty() {
            self.out.push(b'\n');
            self.line += 1;
            if has_blank_line {
                self.out.push(b'\n');
                self.line += 1;
            }
        }
        self.line_start = self.out.len();
        let level = self.levels.use_current();
        self.out
            .resize(self.out.len() + level * self.widths.indent, b' ');
    }

    pub(super) fn is_at_line_start(&self) -> bool {
        self.out[self.line_start..].iter().all(|&byte| byte == b' ')
    }

    /// Separates a token from the one before, without a line break unless one is needed.
    pub(super) fn separate(&mut self) {
        if self.must_break {
            self.new_line(false);
        } else {
            self.space();
        }
    }

    pub(super) fn space(&mut self) {
        if self.out.len() > self.line_start && self.out.last() != Some(&b' ') {
            self.out.push(b' ');
        }
    }

    pub(super) fn text(&mut self, token: &Token) {
        let text = token.text(self.source);
        let spaced = match token.kind {
            Kind::Arithmetic | Kind::ArithmeticExpansion => arithmetic::space_out(text),
            _ => None,
        };
        let written = match (token.kind, text) {
            (Kind::SubstitutionOpen, b"`") => &b"$("[..],
            (Kind::SubstitutionClose, b"`") => b")",
            (Kind::BranchEnd, b"") => b";;",
            _ => spaced.as_deref().unwrap_or(text),
        };
        self.out.extend_from_slice(written);
        if token.kind == Kind::HeredocRedirect {
            self.heredocs += 1;
        }
        if token.has(Token::MULTILINE) {
            self.line += memchr::memchr_iter(b'\n', text).count();
            let last = memchr::memrchr(b'\n', text).map_or(0, |last| text.len() - last - 1);
            self.line_start = self.out.len() - last;
        }
    }

    /// Returns how many columns are left on the line.
    pub(super) fn room(&self) -> usize {
        self.widths
            .line
            .saturating_sub(align::width(&self.out[self.line_start..]))
    }
}
