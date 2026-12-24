//! Reads Swift, and formats it like swift-format.

mod gaps;
mod item;
mod lex;
mod measure;
mod operator;
mod parse;
mod print;
mod regex;
mod stream;
mod token;
mod tree;
mod trivia;
mod verify;

pub use token::{Kind, Piece, PieceKind, Token};
pub use tree::{Child, Id, NONE, Node, Tree};

use crate::{Style, Unformattable};
use gaps::{Gaps, IGNORE_FILE};
use stream::Stream;

const INDENT: usize = 2;

/// A Swift file, whose buffers can be used again for the next one.
#[derive(Default)]
pub struct File {
    pub tree: Tree,
    scratch: parse::Scratch,
}

impl File {
    pub fn read(&mut self, source: &str) -> Result<(), Unformattable> {
        lex::lex(source, &mut self.scratch.input)?;
        parse::parse(source, &mut self.tree, &mut self.scratch)
    }
}

/// How often a result is formatted again until that changes nothing.
const MAX_ROUNDS: usize = 8;

/// Formats files, reusing its buffers between them.
#[derive(Default)]
pub(crate) struct Formatter {
    before: File,
    after: File,
    gaps: Gaps,
    after_gaps: Gaps,
    buffers: Buffers,
    again: Vec<u8>,
}

#[derive(Default)]
struct Buffers {
    notes: stream::Notes,
    items: stream::Items,
    printer: measure::Buffers,
}

fn layout(
    source: &str,
    file: &File,
    gaps: &mut Gaps,
    style: Style,
    buffers: &mut Buffers,
    out: &mut Vec<u8>,
) -> Result<(), Unformattable> {
    let Buffers {
        notes,
        items,
        printer,
    } = buffers;
    gaps.move_comments(&file.tree, source);
    Stream::new(source, &file.tree, gaps, notes, items)
        .hugging(style.hug)
        .fill()?;
    print::print(source, items, style.widths(INDENT), printer, out);
    Ok(())
}

impl Formatter {
    /// The source of the last file that was formatted.
    pub(crate) fn source(&self) -> &File {
        &self.before
    }

    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let text = std::str::from_utf8(source).map_err(|error| Unformattable {
            offset: error.valid_up_to(),
            reason: "it is not UTF-8, which Swift files have to be",
        })?;
        self.before.read(text)?;
        self.gaps.read(text, &self.before.tree.tokens);
        if self.gaps.is_ignored(text, 0, IGNORE_FILE) {
            out.clear();
            out.extend_from_slice(source);
            return Ok(());
        }
        layout(
            text,
            &self.before,
            &mut self.gaps,
            style,
            &mut self.buffers,
            out,
        )?;
        if out == source {
            return Ok(());
        }
        self.gaps.read(text, &self.before.tree.tokens);
        for _ in 0..MAX_ROUNDS {
            let new = std::str::from_utf8(out).map_err(|_| verify::FAILED)?;
            self.after.read(new).map_err(|_| verify::FAILED)?;
            self.after_gaps.read(new, &self.after.tree.tokens);
            let before = verify::Side {
                source: text,
                tree: &self.before.tree,
                gaps: &self.gaps,
            };
            before.check(verify::Side {
                source: new,
                tree: &self.after.tree,
                gaps: &self.after_gaps,
            })?;
            layout(
                new,
                &self.after,
                &mut self.after_gaps,
                style,
                &mut self.buffers,
                &mut self.again,
            )?;
            if self.again == *out {
                return Ok(());
            }
            std::mem::swap(out, &mut self.again);
        }
        Err(verify::FAILED)
    }
}
