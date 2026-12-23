mod languages;
mod scan;

pub use languages::{LANGUAGES, for_path, script, shell};
pub use scan::{
    Kind, Scanner, Span,
    component::{Component, ComponentReader, Malformed, Script},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grammar {
    Plain,
    WordStartComments,
    Python,
    Rust,
    C,
    EcmaScript(Dialect),
    Component(Framework),
}

impl Grammar {
    pub fn has_jsx(self) -> bool {
        matches!(self, Self::EcmaScript(Dialect::Tsx | Dialect::JavaScript))
    }
}

/// What a file with scripts between its markup is written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framework {
    Svelte,
    Vue,
}

/// Which extensions to ECMAScript a file can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// Types, and `<T>value` casts instead of JSX.
    TypeScript,
    /// Types and JSX.
    Tsx,
    /// JSX.
    JavaScript,
}

#[derive(Debug)]
pub struct Block {
    pub open: &'static str,
    pub close: &'static str,
    pub nests: bool,
}

#[derive(Debug)]
pub struct Quote {
    pub delimiter: &'static str,
    pub escapes: bool,
    pub multiline: bool,
}

#[derive(Debug)]
pub struct Syntax {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
    pub filenames: &'static [&'static str],
    pub line_comments: &'static [&'static str],
    pub blocks: &'static [Block],
    pub quotes: &'static [Quote],
    pub grammar: Grammar,
    pub line_limit_applies: bool,
    pub trims_whitespace: bool,
}
