use super::{
    blanks::Next,
    lex::{Lexer, Unit},
    suite::{INDENT, Suite, is_switch},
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
        let before = unit.leading[..=off].to_vec();
        self.leading_comments(source, &before, depth, Next::Comment, 2, out);
        let column = self.block().column;
        if (self.blocks.len() - 1) * INDENT != column as usize || comment.column != column {
            let start = comment.start as usize;
            return lexer.fail(start, "`# fmt: off` is inside a block that has to move");
        }
        out.pop();
        let start = comment.end as usize;
        let mut end = start;
        let mut searched = off + 1;
        let mut found = !unit.tokens.is_empty();
        loop {
            let on = unit.leading[searched..]
                .iter()
                .position(|comment| is_switch(source, *comment, b"on") && comment.column >= column);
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
}
