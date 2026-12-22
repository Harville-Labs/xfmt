use memchr::memmem;
use xfmt_layout::{Page, write_spaces};
use xfmt_syntax::Scanner;

use super::{
    blanks::{Previous, Scope},
    docstring,
    head::Head,
    layout::{Layout, Level, comment_text, reserved_width},
    lex::{End, Lexer, Unit},
    plan,
    spacing::{self, Shape},
    suite::{INDENT, Suite},
    token::{Comment, Kind, MULTILINE},
    verbatim::ends_kept,
    verify::changed,
};
use crate::{Style, Unformattable};

const LIMIT: usize = 100;
const STUB: &[u8] = b"...";
const MAX_ROUNDS: usize = 4;

/// A body that is only `...` and stays on its header's line.
#[derive(Debug, Clone, Copy)]
pub(super) struct Stub {
    pub(super) comment: Option<Comment>,
}

impl Suite {
    pub(super) fn write(
        &mut self,
        scanner: &Scanner,
        lexer: &mut Lexer,
        unit: &mut Unit,
        shape: Shape,
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let source = lexer.source;
        let indent = (self.blocks.len() - 1) * INDENT;
        write_spaces(out, indent);
        let is_docstring = self.is_docstring(source, unit);
        let body = self.stub_body(lexer, unit)?;
        if ends_kept(source, unit) {
            let end = unit.tokens[unit.tokens.len() - 1].end as usize;
            out.extend_from_slice(&source[unit.tokens[0].start as usize..end]);
            if is_docstring {
                self.block().previous = Previous::Docstring;
            }
        } else if is_docstring {
            let text = unit.tokens[0].text();
            docstring::write(self.doc.bytes(source, text), indent, out);
            self.block().previous = Previous::Docstring;
        } else if shape == Shape::Plain
            && !unit.has_inner_comment
            && self.fits(source, unit, indent, body)
        {
            if !self.verifier.keeps_tokens(source, unit, &self.doc) {
                return Err(changed(unit));
            }
            for token in &unit.tokens {
                if token.space {
                    out.push(b' ');
                }
                out.extend_from_slice(self.doc.bytes(source, token.text()));
            }
        } else {
            return self.lay_out(scanner, source, unit, body, style, out);
        }
        if body.is_some() {
            out.push(b' ');
            out.extend_from_slice(STUB);
        }
        let last = unit.tokens.len() as u32;
        let trailing = unit
            .comments
            .iter()
            .filter(|comment| comment.before == last);
        for comment in trailing.chain(body.as_ref().and_then(|b| b.comment.as_ref())) {
            out.extend_from_slice(b"  ");
            let (text, _) = comment_text(source, *comment, &mut self.doc);
            out.extend_from_slice(self.doc.bytes(source, text));
        }
        self.end_unit(unit, body, out);
        Ok(())
    }

    pub(super) fn is_docstring_place(&mut self) -> bool {
        let block = *self.block();
        !block.has_statement && !matches!(block.scope, Scope::Clause | Scope::Match)
    }

    pub(super) fn is_docstring(&mut self, source: &[u8], unit: &Unit) -> bool {
        self.is_docstring_place()
            && unit.tokens.len() == 1
            && unit.tokens[0].kind == Kind::String
            && !matches!(
                source[unit.tokens[0].start as usize],
                b'b' | b'B' | b'f' | b'F' | b't' | b'T'
            )
            && !matches!(source[unit.tokens[0].start as usize + 1], b'b' | b'B')
    }

    pub(super) fn end_unit(&mut self, unit: &Unit, body: Option<Stub>, out: &mut Vec<u8>) {
        self.opens = match unit.head {
            _ if unit.end != End::Header => None,
            Head::Def => Some(Scope::Function),
            Head::Class => Some(Scope::Class),
            Head::Match => Some(Scope::Match),
            _ => Some(Scope::Clause),
        };
        if body.is_some() {
            self.opens = None;
            if unit.head == Head::Def {
                self.block().previous = Previous::StubFunction;
            }
        }
        out.push(b'\n');
    }

    /// Reads a body that is only `...`, for a header that keeps it on its line.
    fn stub_body(&mut self, lexer: &mut Lexer, unit: &Unit) -> Result<Option<Stub>, Unformattable> {
        let keeps = matches!(unit.head, Head::Def | Head::Class)
            && unit.end == End::Header
            && unit
                .comments
                .last()
                .is_none_or(|c| (c.before as usize) < unit.tokens.len());
        if !keeps {
            return Ok(None);
        }
        let Some(end) = lexer.stub_body(self.block().column) else {
            return Ok(None);
        };
        let comment = lexer.resume_after_stub(end)?;
        Ok(Some(Stub { comment }))
    }

    fn fits(&mut self, source: &[u8], unit: &Unit, indent: usize, body: Option<Stub>) -> bool {
        let mut width = indent + body.map_or(0, |_| STUB.len() + 1);
        for token in &unit.tokens {
            if token.has(MULTILINE) {
                return false;
            }
            width += token.width as usize + usize::from(token.space);
        }
        for comment in unit
            .comments
            .iter()
            .chain(body.as_ref().and_then(|b| b.comment.as_ref()))
        {
            let (text, columns) = comment_text(source, *comment, &mut self.doc);
            width += reserved_width(self.doc.bytes(source, text), columns);
        }
        width <= LIMIT
    }

    /// Lays a unit out, and does it again as long as a comment moves past a token, because its
    /// new place can change which brackets have to break.
    fn lay_out(
        &mut self,
        scanner: &Scanner,
        source: &[u8],
        unit: &Unit,
        body: Option<Stub>,
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let start = out.len();
        let offset = unit.tokens[0].start as usize;
        let mut moved = self.lay_out_once(scanner, source, unit, body, style, out)?;
        for _ in 0..MAX_ROUNDS {
            if !moved {
                self.end_unit(unit, body, out);
                return Ok(());
            }
            let text = out.split_off(start);
            let laid_out = self.lay_out_again(scanner, &text, style, out);
            moved = laid_out.map_err(|error| Unformattable { offset, ..error })?;
        }
        Err(Unformattable {
            offset,
            reason: "the comments in this statement have no settled place",
        })
    }

    fn lay_out_again(
        &mut self,
        scanner: &Scanner,
        text: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<bool, Unformattable> {
        let mut spans = Vec::new();
        scanner.scan(text, |span| spans.push(span));
        self.doc.clear();
        self.doc.clear_scratch();
        let mut lexer = Lexer::new(text, &spans, 0);
        let mut unit = Unit::new();
        lexer.next(&mut unit, &mut self.doc)?;
        settle_head(&mut unit);
        spacing::annotate(&mut unit).map_err(|offset| Unformattable {
            offset,
            reason: "an operator is missing between these expressions",
        })?;
        let body = self.stub_body(&mut lexer, &unit)?;
        self.lay_out_once(scanner, text, &unit, body, style, out)
    }

    fn lay_out_once(
        &mut self,
        scanner: &Scanner,
        source: &[u8],
        unit: &Unit,
        body: Option<Stub>,
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<bool, Unformattable> {
        let plan = plan::plan(unit, &mut self.tree)?;
        self.stack.clear();
        let mut layout = Layout {
            source,
            tokens: &unit.tokens,
            comments: &unit.comments,
            next_comment: 0,
            tree: &self.tree,
            doc: &mut self.doc,
            level: Level::Statement,
            style,
            stack: std::mem::take(&mut self.stack),
        };
        layout.statement(unit.head, plan);
        self.stack = layout.stack;
        if let Some(body) = body {
            self.doc.space();
            for &byte in STUB {
                self.doc.byte(byte);
            }
            if let Some(comment) = body.comment {
                let (text, width) = comment_text(source, comment, &mut self.doc);
                let reserved = reserved_width(self.doc.bytes(source, text), width);
                self.doc.suffix(text, reserved);
            }
        }
        let indent = (self.blocks.len() - 1) * INDENT;
        let page = Page {
            limit: LIMIT,
            indent_width: INDENT,
            indent,
            column: indent,
        };
        let start = out.len();
        self.printer.print(&mut self.doc, source, page, out);
        let written = &out[start..];
        let written = match body {
            Some(_) => &written[..memmem::rfind(written, b" ...").unwrap_or(written.len())],
            None => written,
        };
        self.verifier
            .check(scanner, source, unit, &self.tree, written)
    }
}

/// Turns `match`, `case` and `type` back into names where they start an expression.
pub(super) fn settle_head(unit: &mut Unit) {
    let is_name = match unit.head {
        Head::Match | Head::Case => unit.end != End::Header || unit.tokens.len() == 2,
        Head::TypeAlias => unit.kind(1) != Kind::Name,
        _ => false,
    };
    if is_name {
        unit.head = Head::Expression;
    }
}
