//! What the rest of a run has to know about a file once the file itself has been read.

mod bindings;
mod fields;
mod fingerprint;
mod go;
mod imports;
mod links;
mod lua;
mod names;
mod outline;
mod python;
mod results;
mod rust;
mod script;
mod terraform;
mod versions;

use std::{ops::Range, path::Path};

use memchr::{memchr_iter, memmem, memrchr};
use xfmt_syntax::Syntax;

use crate::{
    Linter,
    token::{Token, Tokens},
};

pub use self::fields::{Field, Fields};
pub(crate) use self::go::each_import;
pub use self::links::{Definition, Kind, Link, LinkKind, Links, Moment, Wanted};
pub use self::names::{file_stems, name_hash, names_in};
pub use self::results::{Callable, Dropped, Holder, Results};
pub use self::terraform::{Address, Terraform};
pub use self::versions::Version;
use self::{
    fingerprint::Fingerprints,
    names::Names,
    outline::{Body, Outline},
};

const LONGEST_ATTRIBUTE: usize = 16;
const TEST_NAMES: &[&[u8]] = &[b"test", b"Test", b"Benchmark", b"Fuzz", b"Example"];
const SAMPLES: &[&str] = &[
    "benches",
    "benchmarks",
    "demo",
    "demos",
    "dist",
    "example",
    "examples",
    "fixtures",
    "samples",
    "test-fixtures",
    "testdata",
];
const ATTRIBUTES: &[&[u8]] = &[
    b"test",
    b"bench",
    b"rstest",
    b"proptest",
    b"Test",
    b"ParameterizedTest",
    b"Fact",
    b"Theory",
    b"TestMethod",
];

/// A place in the text that a run leaves behind, counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Spot {
    pub line: u32,
    pub column: u32,
}

impl Spot {
    /// The place right after a text.
    pub fn after(text: &[u8]) -> Self {
        let start = Self { line: 1, column: 1 };
        Spots::new(text, start).locate(text.len())
    }
}

/// A function that is long enough for a copy of it to matter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Function {
    pub spot: Spot,
    /// A hash of its name.
    pub name: u32,
    /// Equal for functions that only differ in layout, comments and the names of variables.
    pub shape: u64,
    pub last_line: u32,
}

#[derive(Debug, Clone, Default)]
pub struct Summary {
    pub language: &'static str,
    /// Whether the file shows how to use something, is data for a test, or is what a build made.
    pub is_sample: bool,
    /// Every name that the file mentions, as hashes.
    pub mentions: Vec<u32>,
    /// The files that its strings could mean, as hashes of their names without an extension.
    pub files: Vec<u32>,
    /// Its functions, unless it is a sample, which can copy others.
    pub functions: Vec<Function>,
    pub links: Links,
    /// What a Go or Rust file imports, if the linter was asked for it.
    pub imports: Links,
    pub results: Results,
    pub terraform: Terraform,
    pub fields: Fields,
    /// The functions of a script that are there in more than one version.
    pub versions: Vec<Version>,
    /// Whether a script lists its own packages in a comment at its top.
    pub has_own_packages: bool,
}

impl Summary {
    /// A run keeps the summaries of all files at once.
    pub(crate) fn without_spare_room(mut self) -> Self {
        cut(&mut self.mentions);
        cut(&mut self.files);
        cut(&mut self.functions);
        self.links.cut();
        self.imports.cut();
        self.results.cut();
        self.terraform.cut();
        self.fields.cut();
        cut(&mut self.versions);
        self
    }
}

/// Moves a list to memory of its size. Shrinking can leave it in a place twice as large.
fn cut<T: Clone>(list: &mut Vec<T>) {
    if list.capacity() > list.len() {
        *list = list.as_slice().to_vec();
    }
}

/// Makes summaries, reusing its buffers between files.
#[derive(Default)]
pub(crate) struct Summarizer {
    names: Names,
    outline: Outline,
    fingerprints: Fingerprints,
    /// Whether to note what Go and Rust files import.
    pub(crate) reads_imports: bool,
}

/// One text and its tokens.
#[derive(Clone, Copy)]
pub(crate) struct Script<'a> {
    pub(crate) path: &'a Path,
    pub(crate) syntax: &'a Syntax,
    pub(crate) source: &'a [u8],
    /// Where the text starts in its file.
    pub(crate) start: Spot,
}

impl Linter {
    /// Sums up what is around the scripts of a component.
    pub(crate) fn sum_up_markup(&mut self, source: &[u8], scripts: &[Range<usize>]) {
        let summary = self.summary.get_or_insert_default();
        let mut start = 0;
        let ends = scripts.iter().map(|script| (script.start, script.end));
        for (end, next) in ends.chain([(source.len(), source.len())]) {
            let markup = source.get(start..end).unwrap_or_default();
            let words = names_in(markup);
            summary.mentions.extend(words.map(name_hash));
            summary.files.extend(file_stems(markup).map(name_hash));
            start = next;
        }
        summary.mentions.sort_unstable();
        summary.mentions.dedup();
    }
}

impl Summarizer {
    pub(crate) fn read(&mut self, script: Script, tokens: &mut Tokens, summary: &mut Summary) {
        summary.language = script.syntax.name;
        summary.is_sample = is_sample(script.path);
        self.names
            .read(script.source, tokens, script.syntax.name == "Python");
        let links = &mut summary.links;
        match script.syntax.name {
            "TypeScript" => {
                script::Reader::new(script, &tokens.list, &self.names, links).read();
            }
            "Python" => {
                summary.has_own_packages = memmem::find(script.source, b"# /// script").is_some();
                python::Reader::new(script, &tokens.list, &self.names, links).read();
            }
            "Terraform" => terraform::read(script, &mut summary.terraform),
            "Go" => {
                go::read(script, &tokens.list, &self.names, summary);
                let fields = &mut summary.fields;
                fields::Reader::new(script, &tokens.list, &self.names, fields).read();
            }
            "Rust" => rust::read(script, &tokens.list, &self.names, links),
            _ => {}
        }
        let has_versions =
            self.names.may_have_versions && matches!(script.syntax.name, "Python" | "TypeScript");
        if has_versions {
            summary.versions = versions::read(script, &tokens.list);
        }
        if self.reads_imports {
            summary.imports = imports::read(script, &tokens.list);
        }
        summary.mentions.extend(self.names.mentions());
        summary.files.append(&mut self.names.files);
        if summary.is_sample {
            return;
        }
        self.outline.read(&script, &tokens.list);
        let mut spots = Spots::new(script.source, script.start);
        let bodies = self.outline.bodies.iter();
        let is_helper = |body: &&Body| body.is_named && !is_test(&script, &tokens.list, body);
        for body in bodies.filter(is_helper) {
            let function = self
                .fingerprints
                .take(&script, &tokens.list, &self.names, body);
            if let Some(function) = function {
                let spot = spots.locate(tokens.list[body.name].start());
                let last = tokens.list[body.end - 1].start();
                summary.functions.push(Function {
                    spot,
                    last_line: spot.line + spots.lines_until(last),
                    ..function
                });
            }
        }
    }
}

fn is_sample(path: &Path) -> bool {
    let folders = path.parent().into_iter().flat_map(Path::components);
    let mut names = folders.filter_map(|part| part.as_os_str().to_str());
    names.any(|name| SAMPLES.contains(&name))
}

/// Whether a function is a test case or a macro that looks like one, and not something to call.
fn is_test(script: &Script, tokens: &[Token], body: &Body) -> bool {
    let name = tokens[body.name].text(script.source);
    let is_macro = matches!(script.syntax.name, "C" | "C++")
        && name
            .iter()
            .all(|byte| !byte.is_ascii_lowercase() && *byte < 0x80);
    if is_macro || TEST_NAMES.iter().any(|test| name.starts_with(test)) {
        return true;
    }
    let from = body.name.saturating_sub(LONGEST_ATTRIBUTE);
    let before = &tokens[from..body.name];
    let start = before
        .iter()
        .rposition(|token| token.code().is_any(b"{};"))
        .map_or(0, |at| at + 1);
    before[start..].iter().any(|token| {
        let word = token.text(script.source);
        token.code().is_word() && ATTRIBUTES.contains(&word)
    })
}

/// Turns offsets into places. It is quick if each one is near the last.
pub(crate) struct Spots<'a> {
    source: &'a [u8],
    start: Spot,
    at: usize,
    line: u32,
    /// How many characters there are before `at` on its line.
    column: usize,
}

impl<'a> Spots<'a> {
    pub(crate) fn new(source: &'a [u8], start: Spot) -> Self {
        Self {
            source,
            start,
            at: 0,
            line: 0,
            column: 0,
        }
    }

    pub(crate) fn locate(&mut self, offset: usize) -> Spot {
        let is_back = offset < self.at;
        let between = &self.source[offset.min(self.at)..offset.max(self.at)];
        let lines = memchr_iter(b'\n', between).count();
        let lines = u32::try_from(lines).unwrap_or(u32::MAX);
        if lines > 0 {
            let before = &self.source[..offset];
            let line_start = memrchr(b'\n', before).map_or(0, |newline| newline + 1);
            self.column = characters(&before[line_start..]);
        } else if is_back {
            self.column -= characters(between);
        } else {
            self.column += characters(between);
        }
        if is_back {
            self.line -= lines;
        } else {
            self.line += lines;
        }
        self.at = offset;
        let column = u32::try_from(self.column).unwrap_or(u32::MAX);
        let first_column = if self.line == 0 { self.start.column } else { 1 };
        Spot {
            line: self.start.line + self.line,
            column: first_column.saturating_add(column),
        }
    }

    /// How many lines there are between the last place and an offset after it.
    fn lines_until(&self, offset: usize) -> u32 {
        let lines = memchr_iter(b'\n', &self.source[self.at..offset]).count();
        u32::try_from(lines).unwrap_or(u32::MAX)
    }
}

fn characters(text: &[u8]) -> usize {
    text.iter().filter(|&&byte| byte & 0xC0 != 0x80).count()
}

fn code_at(tokens: &[Token], index: usize) -> crate::code::Code {
    tokens
        .get(index)
        .map_or(crate::code::Code::NONE, Token::code)
}
