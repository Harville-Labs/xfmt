//! Reads Go, and formats it exactly like gofmt.

mod align;
mod children;
mod constraint;
mod document;
mod lex;
mod number;
mod order;
mod parse;
mod print;
mod remarks;
mod token;
mod tree;
mod verify;

pub use token::{Comment, Kind, Token};
pub use tree::{At, Id, List, Node, Tree};

use crate::Unformattable;

/// How often a result is formatted again until that changes nothing.
const MAX_ROUNDS: usize = 8;

/// A Go file, whose buffers can be used again for the next one.
#[derive(Default)]
pub struct File {
    lexed: lex::Lexed,
    pub tree: Tree,
    scratch: parse::Scratch,
}

impl File {
    pub fn read(&mut self, source: &str) -> Result<(), Unformattable> {
        self.lexed.read(source)?;
        parse::parse(&self.lexed.tokens, &mut self.tree, &mut self.scratch)
    }

    /// The tokens, without comments. The first is a placeholder.
    pub fn tokens(&self) -> &[Token] {
        &self.lexed.tokens
    }

    pub fn comments(&self) -> &[Comment] {
        &self.lexed.comments
    }
}

/// Formats files, reusing its buffers between them.
#[derive(Default)]
pub(crate) struct Gofmt {
    before: File,
    /// Whether `before` still says what the source does.
    is_before_kept: bool,
    after: File,
    buffers: print::Buffers,
    aligner: align::Aligner,
    again: Vec<u8>,
}

impl Gofmt {
    /// The source of the last file that was formatted.
    pub(crate) fn source(&self) -> Option<&File> {
        self.is_before_kept.then_some(&self.before)
    }

    pub(crate) fn format(&mut self, source: &[u8], out: &mut Vec<u8>) -> Result<(), Unformattable> {
        self.is_before_kept = false;
        let source = std::str::from_utf8(source).map_err(|error| Unformattable {
            offset: error.valid_up_to(),
            reason: "it is not UTF-8, which Go files have to be",
        })?;
        self.before.read(source)?;
        self.is_before_kept = !print(
            &mut self.before,
            source,
            &mut self.buffers,
            &mut self.aligner,
            out,
        );
        if out == source.as_bytes() {
            return Ok(());
        }
        let comparable = verify::Side::new(&self.before, source);
        for _ in 0..MAX_ROUNDS {
            let text = std::str::from_utf8(out).map_err(|_| verify::FAILED)?;
            self.after.read(text).map_err(|_| verify::FAILED)?;
            comparable.check(verify::Side::new(&self.after, text))?;
            print(
                &mut self.after,
                text,
                &mut self.buffers,
                &mut self.aligner,
                &mut self.again,
            );
            if self.again == *out {
                return Ok(());
            }
            std::mem::swap(out, &mut self.again);
        }
        Err(verify::FAILED)
    }
}

/// Prints a file and returns whether that sorted something in it.
fn print(
    file: &mut File,
    source: &str,
    buffers: &mut print::Buffers,
    aligner: &mut align::Aligner,
    out: &mut Vec<u8>,
) -> bool {
    let is_sorted = order::sort(source, &mut file.lexed, &mut file.tree);
    print::Printer::new(source, &file.lexed, &file.tree, buffers).print();
    aligner.align(&buffers.output, out);
    is_sorted
}
