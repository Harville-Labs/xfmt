//! Reads Luau and Lua, and formats them much like `StyLua`.

mod lex;
mod parse;
mod quotes;
mod token;
mod tree;
mod verify;
mod write;

pub use token::{Comment, Kind, Token};
pub use tree::{Id, Node, Part, Tree};

pub use xfmt_syntax::LuaDialect as Dialect;

use crate::{
    Style, Unformattable,
    typescript::{Doc, Printer},
};

const INDENT: usize = 4;
/// How often a result is formatted again until that changes nothing.
const MAX_ROUNDS: usize = 4;

/// Why a file with types for a program that isn't written in Luau is left alone.
pub(crate) const DECLARATIONS: &str = "`declare` belongs in files for the type checker";

/// A file, whose buffers can be used again for the next one.
pub struct File {
    pub tree: Tree,
    dialect: Dialect,
}

impl File {
    pub fn new(dialect: Dialect) -> Self {
        Self {
            tree: Tree::default(),
            dialect,
        }
    }

    pub fn read(&mut self, source: &[u8]) -> Result<(), Unformattable> {
        let tree = &mut self.tree;
        lex::lex(source, self.dialect, &mut tree.tokens, &mut tree.comments)?;
        parse::parse(source, self.dialect, tree)
    }
}

/// Formats files, reusing its buffers between them.
pub(crate) struct Formatter {
    before: File,
    after: File,
    doc: Doc,
    printer: Printer,
    again: Vec<u8>,
}

impl Formatter {
    pub(crate) fn new(dialect: Dialect) -> Self {
        Self {
            before: File::new(dialect),
            after: File::new(dialect),
            doc: Doc::default(),
            printer: Printer::default(),
            again: Vec::new(),
        }
    }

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
        self.before.read(source)?;
        let (doc, printer) = (&mut self.doc, &mut self.printer);
        write::write(source, &self.before.tree, style, doc, printer, out)?;
        if out == source {
            return Ok(());
        }
        let before = verify::Side {
            source,
            tree: &self.before.tree,
        };
        for _ in 0..MAX_ROUNDS {
            self.after.read(out).map_err(|_| verify::FAILED)?;
            before.check(verify::Side {
                source: out,
                tree: &self.after.tree,
            })?;
            write::write(out, &self.after.tree, style, doc, printer, &mut self.again)?;
            if self.again == *out {
                return Ok(());
            }
            std::mem::swap(out, &mut self.again);
        }
        Err(verify::FAILED)
    }
}
