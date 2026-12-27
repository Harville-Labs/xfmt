mod c;
pub mod css;
pub mod dockerfile;
pub mod go;
pub mod hcl;
mod json;
pub mod luau;
mod markup;
mod mistakes;
mod python;
mod rows;
mod rust;
pub mod shell;
pub mod swift;
mod toml;
mod typescript;
mod yaml;

pub use mistakes::{Mistake, MistakeFinder};

use std::{fmt, ops::RangeInclusive};

use memchr::memchr;
use xfmt_syntax::{Grammar, Scanner, Span, Syntax};

/// The license of gofmt, whose algorithm the Go formatter follows.
pub const GO_LICENSE: &str = include_str!("go/LICENSE");

/// The license of swift-format, whose layout the Swift formatter follows.
pub const SWIFT_LICENSE: &str = include_str!("swift/LICENSE");

/// Layout choices that a project, or a comparison with another formatter, makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    /// Lets a sole bracketed item share its line with the brackets around it.
    pub hug: bool,
    /// How many spaces one level is indented by, or `None` for what the language usually has.
    pub indent_width: Option<usize>,
    /// How many columns a line may have.
    pub line_width: usize,
}

impl Style {
    /// YAML has a single digit for the indentation of a `|` block, so it can't go past 9.
    pub const INDENT_WIDTHS: RangeInclusive<usize> = 1..=8;
    /// Below 40, a few levels of 8 spaces leave no room for code.
    pub const LINE_WIDTHS: RangeInclusive<usize> = 40..=320;

    fn widths(self, usual_indent: usize) -> Widths {
        Widths {
            indent: self.indent_width.unwrap_or(usual_indent),
            line: self.line_width,
        }
    }
}

impl Default for Style {
    fn default() -> Self {
        Self {
            hug: true,
            indent_width: None,
            line_width: 100,
        }
    }
}

/// The columns that one level of indentation and a whole line take in one language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Widths {
    indent: usize,
    line: usize,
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

const TEMPLATE: &str = "it is a template, which cannot be read until something fills it in";

impl Unformattable {
    /// Whether nobody needs to fix the file, because it is a template, such as a Helm chart, is written
    /// for a shell that has no layout rules, or only declares types.
    pub fn is_intended(&self) -> bool {
        matches!(
            self.reason,
            TEMPLATE | shell::TEMPLATE | shell::OTHER_SHELL | luau::DECLARATIONS
        )
    }
}

impl std::error::Error for Unformattable {}

enum Language {
    C(Box<c::Unit>),
    Component(Box<markup::Component>),
    Go(Box<go::Gofmt>),
    Css(Box<css::Document>),
    Dockerfile(Box<dockerfile::Dockerfile>),
    Hcl(Box<hcl::Hcl>),
    Json(Box<json::Document>),
    Luau(Box<luau::Formatter>),
    Python(Box<python::Suite>),
    Rust(Box<rust::File>),
    Shell(Box<shell::Shell>),
    Swift(Box<swift::Formatter>),
    Toml(Box<toml::Document>),
    TypeScript(Box<typescript::Script>),
    Yaml(Box<yaml::Stream>),
}

/// The syntax of a file that was read to format it.
#[derive(Clone, Copy)]
pub enum Parsed<'a> {
    Go(&'a go::File),
    Luau(&'a luau::File),
    Swift(&'a swift::File),
}

impl<'a> Parsed<'a> {
    pub fn go(self) -> Option<&'a go::File> {
        match self {
            Self::Go(file) => Some(file),
            _ => None,
        }
    }

    pub fn swift(self) -> Option<&'a swift::File> {
        match self {
            Self::Swift(file) => Some(file),
            _ => None,
        }
    }

    pub fn luau(self) -> Option<&'a luau::File> {
        match self {
            Self::Luau(file) => Some(file),
            _ => None,
        }
    }
}

/// Formats files in one language, reusing its buffers between them.
pub struct Formatter {
    pub style: Style,
    scanner: Scanner,
    language: Language,
    unix_source: Vec<u8>,
    unix_spans: Vec<Span>,
}

impl Formatter {
    /// Returns a formatter, or `None` for a language that has no layout rules yet.
    pub fn new(syntax: &'static Syntax) -> Option<Self> {
        let language = match syntax.grammar {
            Grammar::C => Language::C(Box::new(c::Unit::new(syntax.name != "C"))),
            Grammar::Component(framework) => {
                Language::Component(Box::new(markup::Component::new(framework)))
            }
            Grammar::Python => Language::Python(Box::default()),
            Grammar::Rust => Language::Rust(Box::default()),
            Grammar::EcmaScript(dialect) => {
                Language::TypeScript(Box::new(typescript::Script::new(dialect)))
            }
            Grammar::Hcl => Language::Hcl(Box::new(hcl::Hcl::new(syntax.name == "Terraform"))),
            Grammar::Json(notation) => Language::Json(Box::new(json::Document::new(notation))),
            Grammar::Lua(dialect) => Language::Luau(Box::new(luau::Formatter::new(dialect))),
            _ if syntax.name == "CSS" => Language::Css(Box::default()),
            _ if syntax.name == "Dockerfile" => Language::Dockerfile(Box::default()),
            _ if syntax.name == "Go" => Language::Go(Box::default()),
            _ if syntax.name == "Shell" => Language::Shell(Box::default()),
            _ if syntax.name == "Swift" => Language::Swift(Box::default()),
            _ if syntax.name == "TOML" => Language::Toml(Box::default()),
            _ if syntax.name == "YAML" => Language::Yaml(Box::default()),
            _ => return None,
        };
        Some(Self {
            style: Style::default(),
            scanner: Scanner::new(syntax),
            language,
            unix_source: Vec::new(),
            unix_spans: Vec::new(),
        })
    }

    /// What the last file that was formatted says, if a linter can use it as well. It belongs to
    /// the source, not to what was written.
    pub fn parsed(&self) -> Option<Parsed<'_>> {
        if !self.unix_source.is_empty() {
            return None;
        }
        match &self.language {
            Language::Go(file) => file.source().map(Parsed::Go),
            Language::Luau(file) => Some(Parsed::Luau(file.source())),
            Language::Swift(file) => Some(Parsed::Swift(file.source())),
            _ => None,
        }
    }

    /// Writes the formatted source to `out`. The spans must come from scanning `source`.
    pub fn format(
        &mut self,
        source: &[u8],
        spans: &[Span],
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        out.clear();
        self.unix_source.clear();
        if source.len() > u32::MAX as usize / 2 {
            return Err(Unformattable {
                offset: 0,
                reason: "the file is larger than 2 GB",
            });
        }
        let keeps_line_endings = matches!(self.language, Language::Shell(_));
        if keeps_line_endings || memchr(b'\r', source).is_none() {
            return self.format_unix(source, spans, out);
        }
        let mut unix_source = std::mem::take(&mut self.unix_source);
        let mut unix_spans = std::mem::take(&mut self.unix_spans);
        let formatted = remove_carriage_returns(source, &mut unix_source).and_then(|()| {
            unix_spans.clear();
            self.scanner
                .scan(&unix_source, |span| unix_spans.push(span));
            self.format_unix(&unix_source, &unix_spans, out)
        });
        self.unix_source = unix_source;
        self.unix_spans = unix_spans;
        formatted
    }

    fn format_unix(
        &mut self,
        source: &[u8],
        spans: &[Span],
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        match &mut self.language {
            Language::C(unit) => unit.format(source, self.style, out),
            Language::Component(component) => component.format(source, self.style, out),
            Language::Go(file) => file.format(source, out),
            Language::Css(document) => document.format(source, self.style, out),
            Language::Dockerfile(file) => file.format(source, self.style, out),
            Language::Hcl(file) => file.format(source, self.style, out),
            Language::Json(document) => document.format(source, self.style, out),
            Language::Luau(file) => file.format(source, self.style, out),
            Language::Python(suite) => suite.format(&self.scanner, source, spans, self.style, out),
            Language::Rust(file) => file.format(source, self.style, out),
            Language::Shell(shell) => shell.format(source, self.style, out),
            Language::Swift(file) => file.format(source, self.style, out),
            Language::Toml(document) => document.format(source, self.style, out),
            Language::TypeScript(script) => script.format(source, self.style, out),
            Language::Yaml(stream) => stream.format(source, self.style, out),
        }
    }
}

fn remove_carriage_returns(source: &[u8], out: &mut Vec<u8>) -> Result<(), Unformattable> {
    out.clear();
    let mut start = 0;
    while let Some(offset) = memchr(b'\r', &source[start..]) {
        let at = start + offset;
        if source.get(at + 1) != Some(&b'\n') {
            return Err(Unformattable {
                offset: at,
                reason: "a carriage return is not followed by a line feed",
            });
        }
        out.extend_from_slice(&source[start..at]);
        start = at + 1;
    }
    out.extend_from_slice(&source[start..]);
    Ok(())
}
