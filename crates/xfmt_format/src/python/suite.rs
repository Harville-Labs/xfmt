use xfmt_layout::{Doc, Printer, write_spaces};
use xfmt_syntax::{Scanner, Span};

use super::{
    blanks::{self, Next, Previous, Scope},
    canonical, docstring,
    head::Head,
    layout::comment_text,
    lex::{End, Lexer, Unit},
    node::Tree,
    spacing::{self, Shape},
    token::Comment,
    verbatim::ends_kept,
    verify::Verifier,
    write::{Stub, settle_head},
};
use crate::{Style, Unformattable};

pub(super) const INDENT: usize = 4;

#[derive(Debug, Clone, Copy)]
pub(super) struct Block {
    pub(super) column: u32,
    pub(super) scope: Scope,
    pub(super) previous: Previous,
    pub(super) has_statement: bool,
    is_inline: bool,
}

/// Formats a file one unit at a time, reusing every buffer.
#[derive(Default)]
pub(crate) struct Suite {
    pub(super) doc: Doc,
    pub(super) blocks: Vec<Block>,
    unit: Option<Unit>,
    pub(super) printer: Printer,
    pub(super) tree: Tree,
    pub(super) stack: Vec<u32>,
    pub(super) opens: Option<Scope>,
    pub(super) verifier: Verifier,
    canonical: canonical::Buffers,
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
            let mut found = lexer.approach(unit)?;
            let has_switch = unit
                .leading
                .iter()
                .any(|comment| is_switch(source, *comment, b"off"));
            if found && !has_switch && self.copy(&mut lexer, unit, style, out)? {
                continue;
            }
            if found {
                lexer.finish(unit, &mut self.doc)?;
            }
            if self.opens.is_some() && !found {
                return lexer.fail(source.len(), "a block is missing its body");
            }
            while let Some(off) = unit
                .leading
                .iter()
                .position(|c| is_switch(source, *c, b"off"))
            {
                let depth = if found {
                    self.enter(&lexer, unit, unit.tokens[0].start as usize)?
                } else {
                    0
                };
                found = self.verbatim(&mut lexer, unit, off, depth, out)?;
            }
            if !found {
                self.leading_comments(source, &unit.leading, 0, Next::LastComment, 2, out);
                return Ok(());
            }
            let depth = self.enter(&lexer, unit, unit.tokens[0].start as usize)?;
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
    pub(super) fn enter(
        &mut self,
        lexer: &Lexer,
        unit: &Unit,
        start: usize,
    ) -> Result<usize, Unformattable> {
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

    /// Copies a unit that is already formatted. Returns false for any other.
    fn copy(
        &mut self,
        lexer: &mut Lexer,
        unit: &mut Unit,
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<bool, Unformattable> {
        let (source, start) = (lexer.source, lexer.at);
        if !unit.starts_line {
            return Ok(false);
        }
        let depth = self.enter(lexer, unit, start)?;
        let indent = unit.column as usize;
        let is_spaces = start >= indent && source[start - indent..start].iter().all(|&b| b == b' ');
        if indent != depth * INDENT || !is_spaces {
            return Ok(false);
        }
        let is_docstring = self.is_docstring_place();
        if source[start] == b'"'
            || source[start] == b'r' && matches!(source.get(start + 1), Some(b'"' | b'\''))
        {
            let Some(span) = lexer.string_at(start) else {
                return Ok(false);
            };
            let is_tidy = if is_docstring {
                docstring::is_tidy(source, start, span, indent)
            } else {
                docstring::is_tidy_statement(source, start, span)
            };
            if !is_tidy {
                return Ok(false);
            }
            unit.head = Head::Expression;
            unit.end = End::Newline;
            self.space_out(source, unit, depth, is_docstring, out);
            write_spaces(out, indent);
            out.extend_from_slice(&source[start..=span]);
            if is_docstring {
                self.block().previous = Previous::Docstring;
            }
            self.finish(unit);
            lexer.at = span + 1;
            return Ok(true);
        }
        let Some(found) = canonical::read(source, start, indent, style.hug, &mut self.canonical)
        else {
            return Ok(false);
        };
        unit.head = found.head;
        unit.end = found.end_kind;
        self.space_out(source, unit, depth, false, out);
        let written = out.len() + indent;
        out.extend_from_slice(&source[start - indent..found.end]);
        for quote in &self.canonical.quotes {
            out[written + quote - start] = b'"';
        }
        let stub = found.is_stub.then_some(Stub { comment: None });
        self.end_unit(unit, stub, out);
        self.finish(unit);
        lexer.at = (found.end + 1).min(source.len());
        Ok(true)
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
        self.join_kept_line(lexer, unit)?;
        let shape = if ends_kept(lexer.source, unit) {
            Shape::Plain
        } else {
            spacing::annotate(unit).map_err(|offset| Unformattable {
                offset,
                reason: "an operator is missing between these expressions",
            })?
        };
        let is_docstring = self.is_docstring(lexer.source, unit);
        self.space_out(lexer.source, unit, depth, is_docstring, out);
        self.write(scanner, lexer, unit, shape, style, out)?;
        self.finish(unit);
        Ok(())
    }

    /// Writes the comments and blank lines that go before a unit.
    fn space_out(
        &mut self,
        source: &[u8],
        unit: &Unit,
        depth: usize,
        is_docstring: bool,
        out: &mut Vec<u8>,
    ) {
        let next = Next::of(unit.head);
        let is_attached =
            self.leading_comments(source, &unit.leading, depth, next, unit.newlines, out);
        let follows_comment = is_attached && unit.newlines < 2;
        let next = if follows_comment {
            Next::Attached
        } else {
            next
        };
        let next = match next {
            Next::Statement if is_docstring => Next::Docstring,
            _ => next,
        };
        self.blank_lines(next, unit.newlines, out);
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
        let mut follows_own_comment = false;
        for (index, comment) in comments.iter().enumerate() {
            while self.blocks.len() > depth + 1 && self.block().column > comment.column {
                self.close_block();
            }
            let is_own = self.blocks.len() == depth + 1;
            let is_attached = is_own && index >= attached;
            let is_next = is_attached && index > attached && follows_own_comment;
            follows_own_comment = is_own;
            let next = match unit {
                Next::LastComment => Next::LastComment,
                _ if !is_own => Next::LastComment,
                Next::Branch => Next::Branch,
                _ if is_next => Next::Attached,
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
