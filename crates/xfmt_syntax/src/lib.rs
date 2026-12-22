mod languages;
mod scan;

pub use languages::{LANGUAGES, for_path};
pub use scan::{Kind, Scanner, Span};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grammar {
    Plain,
    WordStartComments,
    Python,
    Rust,
    C,
    EcmaScript,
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
