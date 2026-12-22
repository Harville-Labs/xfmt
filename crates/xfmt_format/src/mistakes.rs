use memchr::memmem;
use xfmt_syntax::Syntax;

use crate::{Unformattable, toml, yaml};

/// Something that parses, or nearly does, but does not mean what its author expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mistake {
    DuplicateKey,
    DuplicateTable,
    UndefinedAlias,
    AmbiguousBoolean,
}

/// Finds mistakes in YAML and TOML files, reusing its buffers between them.
#[derive(Default)]
pub struct MistakeFinder {
    unix_source: Vec<u8>,
    stream: yaml::Stream,
}

impl MistakeFinder {
    /// Reports each mistake and its offset. It stops at the first thing it cannot read.
    pub fn find(
        &mut self,
        syntax: &Syntax,
        source: &[u8],
        report: &mut impl FnMut(Mistake, usize),
    ) -> Result<(), Unformattable> {
        let is_yaml = syntax.name == "YAML";
        if !is_yaml && syntax.name != "TOML" {
            return Ok(());
        }
        let source = if memmem::find(source, b"\r\n").is_some() {
            self.unix_source.clear();
            self.unix_source.extend_from_slice(source);
            blank_carriage_returns(&mut self.unix_source);
            &self.unix_source
        } else {
            source
        };
        if is_yaml {
            self.stream.find_mistakes(source, report)
        } else {
            toml::find_mistakes(source, report)
        }
    }
}

/// Turns each Windows line ending into a space and a line break, so that offsets stay the same.
fn blank_carriage_returns(source: &mut [u8]) {
    for at in 1..source.len() {
        if source[at] == b'\n' && source[at - 1] == b'\r' {
            source[at - 1] = b' ';
        }
    }
}
