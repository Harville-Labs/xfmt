mod python;

use std::fmt;

use xfmt_syntax::{Grammar, Span, Syntax};

/// Layout choices that differ from Ruff's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    /// Lets a sole bracketed item share its line with the brackets around it.
    pub hug: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self { hug: true }
    }
}

/// Why a file was left alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unformattable {
    pub offset: usize,
    pub reason: &'static str,
}

impl fmt::Display for Unformattable {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(self.reason)
    }
}

impl std::error::Error for Unformattable {}

/// Formats files, reusing its buffers between them.
#[derive(Default)]
pub struct Formatter {
    pub style: Style,
    python: python::Suite,
}

impl Formatter {
    pub fn supports(syntax: &Syntax) -> bool {
        syntax.grammar == Grammar::Python
    }

    /// Writes the formatted source to `out`. The spans must come from scanning `source`.
    pub fn format(
        &mut self,
        syntax: &Syntax,
        source: &[u8],
        spans: &[Span],
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        out.clear();
        if source.len() > u32::MAX as usize / 2 {
            return Err(Unformattable {
                offset: 0,
                reason: "the file is larger than 2 GB",
            });
        }
        match syntax.grammar {
            Grammar::Python => self.python.format(source, spans, self.style, out),
            _ => {
                out.extend_from_slice(source);
                Ok(())
            }
        }
    }
}
