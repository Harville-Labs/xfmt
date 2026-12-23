use memchr::memmem;
use xfmt_syntax::{Grammar, Syntax};

use crate::{Unformattable, css, json, toml, yaml};

/// Something that parses, or nearly does, but does not mean what its author expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mistake {
    DuplicateKey,
    DuplicateTable,
    UndefinedAlias,
    AmbiguousBoolean,
    DuplicateProperty,
    OverriddenProperty,
    UnknownProperty,
    EmptyRule,
    InvalidColor,
    UnknownUnit,
}

/// Finds mistakes in YAML, TOML, JSON and CSS files, reusing its buffers between them.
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
        if !matches!(syntax.name, "YAML" | "TOML" | "JSON" | "CSS") {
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
        match syntax.grammar {
            Grammar::Json(notation) => json::find_mistakes(source, notation, report),
            _ if syntax.name == "CSS" => css::find_mistakes(source, report),
            _ if syntax.name == "YAML" => self.stream.find_mistakes(source, report),
            _ => toml::find_mistakes(source, report),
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
