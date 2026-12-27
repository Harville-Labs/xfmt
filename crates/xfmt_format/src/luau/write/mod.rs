mod binary;
mod call;
mod comments;
mod expression;
mod function;
mod statement;
mod table;
mod types;

use memchr::memchr;

use super::{
    INDENT,
    token::{Comment, Kind, Token},
    tree::{Id, Node, Part, Tree},
};
use crate::{
    Style, Unformattable, Widths,
    typescript::{Doc, Group, Id as GroupId, Printer, When},
};

const OUT_OF_ORDER: &str = "xfmt could not format this statement. Please report this";

/// Turns a tree into documents, one top-level statement at a time. It writes every token in the
/// order of the source, so that none can get lost.
struct Writer<'a> {
    source: &'a [u8],
    tree: &'a Tree,
    doc: &'a mut Doc,
    hugs: bool,
    next_token: u32,
    next_comment: usize,
    /// Whether a space, a line break or an open bracket comes right before what is written next.
    is_spaced: bool,
    /// Whether what is written next starts a line.
    starts_line: bool,
    /// Whether a comment that runs to the end of its line waits for that end.
    has_line_suffix: bool,
}

pub(super) fn write(
    source: &[u8],
    tree: &Tree,
    style: Style,
    doc: &mut Doc,
    printer: &mut Printer,
    out: &mut Vec<u8>,
) -> Result<(), Unformattable> {
    let start = super::lex::start_of_code(source);
    out.clear();
    out.extend_from_slice(&source[..start]);
    doc.start_file(source);
    let mut writer = Writer {
        source,
        tree,
        doc,
        hugs: style.hug,
        next_token: 0,
        next_comment: 0,
        is_spaced: true,
        starts_line: true,
        has_line_suffix: false,
    };
    writer.file(out, printer, style.widths(INDENT))
}

impl<'a> Writer<'a> {
    fn file(
        &mut self,
        out: &mut Vec<u8>,
        printer: &mut Printer,
        widths: Widths,
    ) -> Result<(), Unformattable> {
        let start = out.len();
        let end = self.source.len() as u32;
        let statements = self.tree.children(self.tree.root());
        let mut at = 0;
        while at < statements.len() || self.has_comment_before(end) {
            self.doc.clear();
            self.start_line();
            let from = statements
                .get(at)
                .map_or(end, |&id| self.tree.first(id).start);
            let is_blank = self.is_blank_before(self.next_position(from));
            if at < statements.len() {
                let first = self.next_token;
                at = self.statement(statements, at, end);
                if self.next_token == first {
                    return Err(self.failure());
                }
            } else {
                self.own_comment();
            }
            self.trailing();
            if is_blank && out.len() > start {
                out.push(b'\n');
            }
            printer.print(self.doc, self.source, widths, out);
            out.push(b'\n');
        }
        if self.peek() == Kind::Eof {
            Ok(())
        } else {
            Err(self.failure())
        }
    }

    fn failure(&self) -> Unformattable {
        Unformattable {
            offset: self.token().start as usize,
            reason: OUT_OF_ORDER,
        }
    }

    fn token(&self) -> Token {
        self.tree.tokens[(self.next_token as usize).min(self.tree.tokens.len() - 1)]
    }

    fn peek(&self) -> Kind {
        self.token().kind
    }

    fn has_newline(&self, start: u32, end: u32) -> bool {
        start < end && memchr(b'\n', &self.source[start as usize..end as usize]).is_some()
    }

    /// Whether the source has an empty line right before `start`.
    fn is_blank_before(&self, start: u32) -> bool {
        let before = self.source[..start as usize].iter().rev();
        let gap = before.take_while(|byte| byte.is_ascii_whitespace() || **byte == b';');
        gap.filter(|&&byte| byte == b'\n').count() > 1
    }

    /// Writes the next token of the source, after the comments before it.
    fn next(&mut self) {
        let token = self.token();
        self.leading(token.start);
        self.boundary();
        self.next_token += 1;
        if token.has_line_breaks() {
            self.doc.long_text(self.source, token.start, token.end);
        } else {
            self.doc.text(self.source, token.start, token.end);
        }
        self.after_text();
        self.is_spaced = matches!(
            token.kind,
            Kind::LeftParen | Kind::LeftSquare | Kind::LeftBrace
        );
    }

    /// Writes some text in place of the next token.
    fn next_as(&mut self, write: impl FnOnce(&[u8], &mut Vec<u8>)) {
        let token = self.token();
        self.leading(token.start);
        self.boundary();
        self.next_token += 1;
        self.doc.scratch(|out| write(token.text(self.source), out));
        self.after_text();
    }

    /// Leaves out the next token.
    fn skip(&mut self) {
        self.next_token += 1;
    }

    /// Writes the next tokens up to one, which isn't written.
    fn until(&mut self, token: u32) {
        while self.next_token < token {
            self.next();
        }
    }

    /// Writes the next tokens up to one, with a space after each.
    fn words(&mut self, token: u32) {
        while self.next_token < token {
            self.next();
            self.space();
        }
    }

    fn after_text(&mut self) {
        self.is_spaced = false;
        self.starts_line = false;
    }

    fn word(&mut self, text: &'static str) {
        self.doc.word(self.source, text);
        self.after_text();
    }

    fn space(&mut self) {
        self.word(" ");
        self.is_spaced = true;
    }

    /// Writes the comma that separates two items, whatever the source has there.
    fn comma(&mut self) {
        self.word(",");
        self.skip();
    }

    /// Adds a place to break.
    fn line(&mut self, is_space: bool, when: When) {
        self.trailing();
        self.doc.line(is_space, when);
        self.start_line();
    }

    fn hard_line(&mut self, is_blank: bool) {
        self.trailing();
        self.doc.hard_line(is_blank);
        self.start_line();
    }

    fn start_line(&mut self) {
        self.is_spaced = true;
        self.starts_line = true;
        self.has_line_suffix = false;
    }

    fn group(&mut self, group: Group, contents: impl FnOnce(&mut Self)) {
        self.doc.open(group);
        contents(self);
        self.doc.close();
    }

    fn indented(&mut self, when: When, contents: impl FnOnce(&mut Self)) {
        self.doc.indent(when);
        contents(self);
        self.doc.dedent(when);
    }

    /// Writes `contents` between two brackets, on lines of their own once the group breaks.
    fn bracketed(&mut self, is_space: bool, close: u32, contents: impl FnOnce(&mut Self)) {
        self.indented(When::BROKEN, |w| {
            w.line(is_space, When::BROKEN);
            contents(w);
            w.closing(close);
        });
        self.line(is_space, When::BROKEN);
    }

    /// Writes nodes with a comma and a place to break between them.
    fn list(&mut self, items: &[Id], mut write: impl FnMut(&mut Self, Id)) {
        for (index, &item) in items.iter().enumerate() {
            if index > 0 {
                self.comma();
                self.line(true, When::BROKEN);
                if self.is_blank_before(self.next_position(self.tree.first(item).start)) {
                    self.doc.line(false, When::BROKEN);
                }
            }
            write(self, item);
        }
    }

    fn is(&self, id: Id, kind: Node) -> bool {
        self.tree.is(id, kind)
    }

    fn comments(&self) -> &'a [Comment] {
        &self.tree.comments
    }

    /// Writes the source of the tokens up to one as it is.
    fn untouched(&mut self, end: u32) {
        let first = self.token();
        self.leading(first.start);
        self.boundary();
        let last = self.tree.tokens[end as usize - 1];
        self.next_token = end;
        while self.has_comment_before(last.end) {
            self.next_comment += 1;
        }
        self.doc.long_text(self.source, first.start, last.end);
        self.after_text();
    }
}
