use memchr::memmem;
use xfmt_layout::{Doc, Page, Printer, write_spaces};
use xfmt_syntax::{Scanner, Span};

use super::{
    blanks::{self, Next, Previous, Scope},
    docstring,
    head::Head,
    layout::{Layout, Level, comment_text, reserved_width},
    lex::{End, Lexer, Unit},
    node::Tree,
    plan,
    spacing::{self, Shape},
    token::{Comment, Kind, MULTILINE},
    verify::Verifier,
};
use crate::{Style, Unformattable};

const LIMIT: usize = 100;
pub(super) const INDENT: usize = 4;
const STUB: &[u8] = b"...";

#[derive(Debug, Clone, Copy)]
pub(super) struct Block {
    pub(super) column: u32,
    pub(super) scope: Scope,
    pub(super) previous: Previous,
    pub(super) has_statement: bool,
    is_inline: bool,
}

/// A body that is only `...` and stays on its header's line.
#[derive(Debug, Clone, Copy)]
struct Stub {
    comment: Option<Comment>,
}

/// Formats a file one unit at a time, reusing every buffer.
#[derive(Default)]
pub(crate) struct Suite {
    pub(super) doc: Doc,
    pub(super) blocks: Vec<Block>,
    unit: Option<Unit>,
    printer: Printer,
    tree: Tree,
    stack: Vec<u32>,
    opens: Option<Scope>,
    verifier: Verifier,
}

impl Suite {
    pub(crate) fn format(
        &mut self,
        scanner: &Scanner,
        source: &[u8],
        spans: &[Span],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let mut unit = self.unit.take().unwrap_or_else(Unit::new);
        let formatted = self.units(scanner, source, spans, style, &mut unit, out);
        self.unit = Some(unit);
        formatted
    }

    fn units(
        &mut self,
        scanner: &Scanner,
        source: &[u8],
        spans: &[Span],
        style: Style,
        unit: &mut Unit,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        self.blocks.clear();
        self.open_block(0, Scope::Module, false);
        let start = if source.starts_with("\u{feff}".as_bytes()) {
            out.extend_from_slice(&source[..3]);
            3
        } else {
            0
        };
        let mut lexer = Lexer::new(source, spans, start);
        loop {
            self.doc.clear();
            self.doc.clear_scratch();
            let mut found = lexer.next(unit, &mut self.doc)?;
            if self.opens.is_some() && !found {
                return lexer.fail(source.len(), "a block is missing its body");
            }
            let depth = if found { self.enter(&lexer, unit)? } else { 0 };
            if let Some(off) = unit
                .leading
                .iter()
                .position(|c| is_switch(source, *c, b"off"))
            {
                found = self.verbatim(&mut lexer, unit, off, depth, out)?;
            }
            if !found {
                self.leading_comments(source, &unit.leading, 0, Next::Comment, 2, out);
                return Ok(());
            }
            let depth = self.enter(&lexer, unit)?;
            self.unit(scanner, &mut lexer, unit, depth, style, out)?;
        }
    }

    fn open_block(&mut self, column: u32, scope: Scope, is_inline: bool) {
        self.opens = None;
        self.blocks.push(Block {
            column,
            scope,
            previous: Previous::Nothing,
            has_statement: false,
            is_inline,
        });
    }

    pub(super) fn block(&mut self) -> &mut Block {
        let last = self.blocks.len() - 1;
        &mut self.blocks[last]
    }

    /// Opens the block a header asked for, and returns the index of the unit's block.
    pub(super) fn enter(&mut self, lexer: &Lexer, unit: &Unit) -> Result<usize, Unformattable> {
        let start = unit.tokens[0].start as usize;
        let outer = self.block().column;
        if let Some(scope) = self.opens {
            let is_inline = !unit.starts_line;
            if unit.column <= outer && !is_inline {
                return lexer.fail(start, "a block is missing its body");
            }
            let column = if is_inline { outer + 1 } else { unit.column };
            self.open_block(column, scope, is_inline);
        }
        if !unit.starts_line {
            return Ok(self.blocks.len() - 1);
        }
        match self
            .blocks
            .iter()
            .rposition(|block| block.column <= unit.column)
        {
            Some(depth) if self.blocks[depth].column == unit.column => Ok(depth),
            _ => lexer.fail(start, "this indentation matches no open block"),
        }
    }

    fn unit(
        &mut self,
        scanner: &Scanner,
        lexer: &mut Lexer,
        unit: &mut Unit,
        depth: usize,
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        settle_head(unit);
        if unit.head == Head::Case && self.blocks[depth].scope != Scope::Match {
            let start = unit.tokens[0].start as usize;
            return lexer.fail(start, "a `case` clause is outside a `match` block");
        }
        let start = unit.tokens[0].start as usize;
        if unit.end != End::Header && unit.head.is_compound() {
            return lexer.fail(start, "this statement never reaches its colon");
        }
        let shape = spacing::annotate(unit).map_err(|offset| Unformattable {
            offset,
            reason: "an operator is missing between these expressions",
        })?;
        let next = match unit.head {
            Head::Def | Head::Class => Next::Definition,
            Head::Decorator => Next::Decorator,
            Head::Import | Head::From => Next::Import,
            head if head.is_clause() => Next::Branch,
            _ => Next::Statement,
        };
        let is_attached =
            self.leading_comments(lexer.source, &unit.leading, depth, next, unit.newlines, out);
        let follows_comment = is_attached && unit.newlines < 2;
        let next = if follows_comment {
            Next::Attached
        } else {
            next
        };
        let next = match next {
            Next::Statement if self.is_docstring(lexer.source, unit) => Next::Docstring,
            _ => next,
        };
        self.blank_lines(next, unit.newlines, out);
        self.write(scanner, lexer, unit, shape, style, out)?;
        self.finish(unit);
        Ok(())
    }

    fn blank_lines(&mut self, next: Next, newlines: u32, out: &mut Vec<u8>) {
        let block = *self.block();
        let count = blanks::between(block.scope, block.previous, next, newlines);
        out.extend((0..count).map(|_| b'\n'));
    }

    /// Writes comments that stand on lines of their own before a unit, closing the blocks that
    /// their indentation leaves, and then the blocks that the unit itself leaves. Returns whether
    /// the last comment is in the unit's own block.
    pub(super) fn leading_comments(
        &mut self,
        source: &[u8],
        comments: &[Comment],
        depth: usize,
        unit: Next,
        newlines: u32,
        out: &mut Vec<u8>,
    ) -> bool {
        let attached = match comments.iter().skip(1).rposition(|c| c.newlines > 1) {
            _ if newlines > 1 => comments.len(),
            Some(last_gap) => last_gap + 1,
            None => 0,
        };
        let outer = &mut self.blocks[depth];
        if unit == Next::Definition && outer.previous == Previous::Decorator && !comments.is_empty()
        {
            outer.previous = Previous::DecoratorComment;
        }
        for (index, comment) in comments.iter().enumerate() {
            while self.blocks.len() > depth + 1 && self.block().column > comment.column {
                self.close_block();
            }
            let is_attached = index >= attached && self.blocks.len() == depth + 1;
            let next = match unit {
                Next::Branch => Next::Branch,
                _ if is_attached && index > attached => Next::Attached,
                Next::Definition | Next::Decorator if is_attached => Next::DefinitionComment,
                Next::Statement if is_attached => Next::StatementComment,
                Next::Import if is_attached => Next::ImportComment,
                _ => Next::Comment,
            };
            self.blank_lines(next, comment.newlines, out);
            self.comment(source, *comment, out);
            let block = self.block();
            block.previous = match block.previous {
                Previous::Decorator | Previous::DecoratorComment => Previous::DecoratorComment,
                Previous::Docstring | Previous::DocstringComment => Previous::DocstringComment,
                _ => Previous::Comment,
            };
        }
        let is_attached = !comments.is_empty() && self.blocks.len() == depth + 1;
        while self.blocks.len() > depth + 1 {
            self.close_block();
        }
        is_attached
    }

    fn comment(&mut self, source: &[u8], comment: Comment, out: &mut Vec<u8>) {
        write_spaces(out, (self.blocks.len() - 1) * INDENT);
        let (text, _) = comment_text(source, comment, &mut self.doc);
        out.extend_from_slice(self.doc.bytes(source, text));
        out.push(b'\n');
    }

    fn write(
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
        let last = unit.comments.last();
        if last.is_some_and(|comment| is_switch(source, *comment, b"skip")) {
            let end = unit.tokens[unit.tokens.len() - 1].end as usize;
            out.extend_from_slice(&source[unit.tokens[0].start as usize..end]);
        } else if is_docstring {
            let text = unit.tokens[0].text();
            docstring::write(self.doc.bytes(source, text), indent, out);
            self.block().previous = Previous::Docstring;
        } else if shape == Shape::Plain
            && !unit.has_inner_comment
            && self.fits(source, unit, indent, body)
        {
            for token in &unit.tokens {
                if token.space {
                    out.push(b' ');
                }
                out.extend_from_slice(self.doc.bytes(source, token.text()));
            }
        } else {
            return self.lay_out(scanner, lexer, unit, body, style, out);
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

    fn is_docstring(&mut self, source: &[u8], unit: &Unit) -> bool {
        let block = *self.block();
        !block.has_statement
            && !matches!(block.scope, Scope::Clause | Scope::Match)
            && unit.tokens.len() == 1
            && unit.tokens[0].kind == Kind::String
            && !matches!(
                source[unit.tokens[0].start as usize],
                b'b' | b'B' | b'f' | b'F' | b't' | b'T'
            )
    }

    fn end_unit(&mut self, unit: &Unit, body: Option<Stub>, out: &mut Vec<u8>) {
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

    fn lay_out(
        &mut self,
        scanner: &Scanner,
        lexer: &mut Lexer,
        unit: &Unit,
        body: Option<Stub>,
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let plan = plan::plan(unit, &mut self.tree)?;
        self.stack.clear();
        let mut layout = Layout {
            source: lexer.source,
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
                let (text, width) = comment_text(lexer.source, comment, &mut self.doc);
                let reserved = reserved_width(self.doc.bytes(lexer.source, text), width);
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
        self.printer.print(&mut self.doc, lexer.source, page, out);
        let written = &out[start..];
        let written = match body {
            Some(_) => &written[..memmem::rfind(written, b" ...").unwrap_or(written.len())],
            None => written,
        };
        self.verifier
            .check(scanner, lexer.source, unit, &self.tree, written)?;
        self.end_unit(unit, body, out);
        Ok(())
    }

    fn finish(&mut self, unit: &Unit) {
        let block = self.block();
        let has_statement = std::mem::replace(&mut block.has_statement, true);
        block.previous = match (unit.head, block.previous) {
            (_, Previous::Docstring) if !has_statement => Previous::Docstring,
            (Head::Def, Previous::StubFunction) => Previous::StubFunction,
            (Head::Def | Head::Class, _) => Previous::Definition,
            (Head::Decorator, _) => Previous::Decorator,
            (Head::Import | Head::From, _) => Previous::Import,
            _ => Previous::Other,
        };
        if unit.end == End::Newline && block.is_inline {
            self.close_block();
        }
    }

    fn close_block(&mut self) {
        let closed = self.blocks.pop().map(|block| block.previous);
        let outer = self.block();
        let ends_in_definition = matches!(
            closed,
            Some(Previous::Definition | Previous::StubFunction | Previous::EndsInDefinition)
        );
        if ends_in_definition && outer.previous == Previous::Other {
            outer.previous = Previous::EndsInDefinition;
        }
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

/// Whether a comment is `# fmt: off`, `# fmt: on` or `# fmt: skip`, as `word` says.
pub(super) fn is_switch(source: &[u8], comment: Comment, word: &[u8]) -> bool {
    let text = &source[comment.start as usize..comment.end as usize];
    text.split(|&byte| byte == b'#').any(|part| {
        part.trim_ascii()
            .strip_prefix(b"fmt:")
            .is_some_and(|rest| rest.trim_ascii() == word)
            || matches!(
                (part.trim_ascii(), word),
                (b"yapf: disable", b"off") | (b"yapf: enable", b"on")
            )
    })
}
