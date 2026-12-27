mod languages;
mod scan;

pub use languages::{LANGUAGES, for_path, script, shell};
pub use scan::{
    Kind, Scanner, Span,
    component::{
        Attribute, AttributeKind, ClassAttribute, Component, ComponentReader, Malformed, Markup,
        NO_NODE, Node, NodeKind, Script,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grammar {
    Plain,
    WordStartComments,
    Yaml,
    /// HCL, where `<<EOF` starts a block of text.
    Hcl,
    Python,
    Rust,
    C,
    EcmaScript(Dialect),
    Component(Framework),
    Json(Notation),
    /// Lua, where `[[` and `[=[` start a text, and Luau, where backticks do too.
    Lua(LuaDialect),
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

/// Which flavour of JSON a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notation {
    /// JSON, with the comments and trailing commas that many tools accept.
    Json,
    Json5,
    /// A manifest that package managers rewrite, always with one value on each line.
    Manifest,
}

/// Which language a file with the syntax of Lua is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LuaDialect {
    /// Lua 5.1 to 5.4 and LuaJIT, or Luau, which many projects keep in `.lua` files.
    Lua,
    Luau,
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
    /// How the names of its files start, for names whose last part no other language claims.
    pub beginnings: &'static [&'static str],
    /// How the names of its files end, for endings with more than one dot.
    pub endings: &'static [&'static str],
    pub line_comments: &'static [&'static str],
    pub blocks: &'static [Block],
    pub quotes: &'static [Quote],
    pub grammar: Grammar,
    pub line_limit_applies: bool,
    pub trims_whitespace: bool,
}
