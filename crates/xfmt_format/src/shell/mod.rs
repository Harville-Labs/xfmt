//! Reads and formats scripts for `sh` and Bash.

mod align;
mod arithmetic;
mod compound;
mod dialect;
mod level;
mod measure;
mod page;
mod parse;
mod quoted;
mod token;
mod verify;
mod words;
mod write;

use memchr::memchr;

pub use dialect::{Dialect, of as dialect};
pub use token::{Kind, Token};

use crate::{Style, Unformattable};

const INDENT: usize = 2;
const WIDTH: usize = 100;
const MAX_DEPTH: usize = 128;
/// How often a result is formatted again until that changes nothing.
const MAX_ROUNDS: usize = 4;

pub(crate) const TEMPLATE: &str =
    "it is a template, which is not a shell script until something fills it in";
pub(crate) const OTHER_SHELL: &str = "it is written for another shell than `sh` or Bash";

/// The tokens of a script, whose buffers can be used again for the next one.
#[derive(Default)]
pub struct Script {
    pub tokens: Vec<Token>,
    /// The commands inside double quotes and `${...}`, in order.
    pub quoted: Vec<Token>,
}

impl Script {
    /// Reads a script for `sh` or Bash.
    pub fn read(&mut self, source: &[u8]) -> Result<(), Unformattable> {
        self.read_as(source, Style::default())
    }

    fn read_as(&mut self, source: &[u8], style: Style) -> Result<(), Unformattable> {
        let fail = |offset, reason| Err(Unformattable { offset, reason });
        if dialect::of(source) == Some(Dialect::Other) {
            return fail(0, OTHER_SHELL);
        }
        if let Some(offset) = memchr(b'\r', source) {
            return fail(
                offset,
                "a shell reads a carriage return as part of a word. Save the file with LF line endings",
            );
        }
        parse::Parser::new(source, &mut self.tokens, &mut self.quoted, style.hug).script()
    }
}

/// Formats scripts, reusing its buffers between them.
#[derive(Default)]
pub(crate) struct Shell {
    before: Script,
    after: Script,
    again: Vec<u8>,
}

impl Shell {
    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let first = source.trim_ascii_start();
        if first.len() < source.len() && first.starts_with(b"#!") {
            return Err(Unformattable {
                offset: source.len() - first.len(),
                reason: "nothing reads a `#!` that isn't at the very start. Move it there, or delete it",
            });
        }
        self.before.read_as(source, style)?;
        write::Writer::new(source, &self.before.tokens, out, style.hug).write();
        if out == source {
            return Ok(());
        }
        for _ in 0..MAX_ROUNDS {
            if self.after.read_as(out, style).is_err() {
                return verify::fail(0);
            }
            verify::same_tokens((source, &self.before.tokens), (out, &self.after.tokens))?;
            write::Writer::new(out, &self.after.tokens, &mut self.again, style.hug).write();
            if self.again == *out {
                return Ok(());
            }
            std::mem::swap(out, &mut self.again);
        }
        verify::fail(0)
    }
}
