//! Reads HCL, and formats it like `terraform fmt`.

mod layout;
mod lex;
mod parse;
mod pieces;
mod token;
mod verify;

pub use parse::{Item, ItemKind};
pub use token::{Kind, Token};

use crate::{Style, Unformattable};

const USUAL_INDENT: usize = 2;

/// An HCL file, whose buffers can be used again for the next one.
#[derive(Default)]
pub struct File {
    pub tokens: Vec<Token>,
    pub items: Vec<Item>,
}

impl File {
    pub fn read(&mut self, source: &[u8]) -> Result<(), Unformattable> {
        lex::read(source, &mut self.tokens)?;
        parse::read(source, &self.tokens, &mut self.items)
    }
}

/// Formats files, reusing its buffers between them.
pub(crate) struct Hcl {
    /// Whether to replace the spellings that Terraform 0.12 made needless.
    is_terraform: bool,
    before: File,
    after: File,
}

impl Hcl {
    pub(crate) fn new(is_terraform: bool) -> Self {
        Self {
            is_terraform,
            before: File::default(),
            after: File::default(),
        }
    }

    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        self.before.read(source)?;
        let mut pieces = pieces::of(&self.before, source, self.is_terraform);
        if style.hug {
            pieces::settle_blank_lines(&mut pieces);
        }
        layout::arrange(&mut pieces, style.widths(USUAL_INDENT).indent);
        layout::write(&pieces, out, style.hug);
        if out == source {
            return Ok(());
        }
        self.after.read(out).map_err(|_| verify::changed())?;
        verify::same_meaning((source, &self.before), (out, &self.after))
    }
}
