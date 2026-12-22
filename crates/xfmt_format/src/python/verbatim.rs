use xfmt_layout::Doc;

use super::{
    blanks::Next,
    lex::{End, Lexer, Unit},
    suite::{INDENT, Suite, is_switch},
    token::Comment,
};
use crate::Unformattable;

impl Suite {
    /// Copies everything from a `# fmt: off` comment to the matching `# fmt: on`, or to the end
    /// of the block. Leaves the first unit after it in `unit`, or returns false at the end.
    pub(super) fn verbatim(
        &mut self,
        lexer: &mut Lexer,
        unit: &mut Unit,
        off: usize,
        depth: usize,
        out: &mut Vec<u8>,
    ) -> Result<bool, Unformattable> {
        let source = lexer.source;
        let comment = unit.leading[off];
        let mut found = !unit.tokens.is_empty();
        let before = unit.leading[..=off].to_vec();
        let own = self
            .blocks
            .iter()
            .rposition(|block| block.column == comment.column);
        let shares_block = own.is_none_or(|own| own <= depth);
        let depth = own.map_or(depth, |own| own.max(depth));
        let after = unit.leading.get(off + 1);
        let newlines = after.map_or(unit.newlines, |comment| comment.newlines);
        let next = if found && shares_block {
            Next::of(unit.head)
        } else {
            Next::Comment
        };
        self.leading_comments(source, &before, depth, next, newlines, out);
        let column = self.block().column;
        if (self.blocks.len() - 1) * INDENT != column as usize || comment.column != column {
            let start = comment.start as usize;
            return lexer.fail(start, "`# fmt: off` is inside a block that has to move");
        }
        out.pop();
        let start = comment.end as usize;
        let mut end = start;
        let mut searched = off + 1;
        loop {
            let on = unit.leading[searched..]
                .iter()
                .position(|comment| is_switch(source, *comment, b"on") && comment.column == column);
            if let Some(on) = on {
                let on = searched + on;
                let next = unit.leading[on];
                let gap = &source[start..next.start as usize];
                out.extend_from_slice(gap.trim_ascii_end());
                out.push(b'\n');
                unit.leading.drain(..on);
                break;
            }
            if !found || unit.starts_line && unit.column < column {
                let rest = unit.leading[searched..].iter();
                for inside in rest.take_while(|comment| comment.column >= column) {
                    end = inside.end as usize;
                    searched += 1;
                }
                out.extend_from_slice(source[start..end].trim_ascii_end());
                out.push(b'\n');
                unit.leading.drain(..searched);
                break;
            }
            end = lexer.at.min(source.len());
            self.doc.clear();
            self.doc.clear_scratch();
            found = lexer.next(unit, &mut self.doc)?;
            searched = 0;
        }
        Ok(found)
    }

    /// Extends a unit to all the statements on its line when the comment after them keeps them
    /// as they are.
    pub(super) fn join_kept_line(
        &mut self,
        lexer: &mut Lexer,
        unit: &mut Unit,
    ) -> Result<(), Unformattable> {
        if unit.end != End::Semicolon || !unit.starts_line {
            return Ok(());
        }
        let place = lexer.place();
        let mut rest = Unit::new();
        let mut doc = Doc::default();
        while !lexer.is_at_line_start() && lexer.next(&mut rest, &mut doc)? {}
        if !ends_kept(lexer.source, &rest) {
            lexer.go_back(place);
            return Ok(());
        }
        unit.tokens.extend(rest.tokens.last());
        unit.end = rest.end;
        let before = unit.tokens.len() as u32;
        unit.comments.clear();
        let last = rest.comments.last();
        unit.comments
            .extend(last.map(|last| Comment { before, ..*last }));
        Ok(())
    }
}

/// Whether a comment at the end of a statement keeps that statement as it is.
pub(super) fn ends_kept(source: &[u8], unit: &Unit) -> bool {
    unit.comments
        .last()
        .is_some_and(|last| is_switch(source, *last, b"skip") || is_switch(source, *last, b"off"))
}
