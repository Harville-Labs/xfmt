mod banned;
mod cases;
mod causes;
mod code;
mod comment;
mod compiler;
mod component;
mod curly;
mod custom;
mod data;
pub mod design;
mod fallback;
mod fix;
mod fstring;
mod functions;
mod go;
mod hcl;
mod hidden;
mod infra;
mod interner;
mod limits;
mod luau;
mod natural;
mod nesting;
mod place;
mod placeholder;
mod project;
mod proof;
mod python;
mod rule;
mod safety;
mod security;
mod shape;
mod shell;
mod spelling;
mod summary;
mod swift;
mod test_module;
mod text;
mod token;
mod variants;
mod workaround;

pub use cases::{Case, Cases, holds_tests};
pub use custom::{Forbidden, Place};
pub use fix::{Edit, Fix, apply};
pub use limits::Limits;
pub use python::is_standard_module;
pub use rule::Rule;
pub use safety::allow_safety_comments;
pub use summary::{
    Address, Callable, Definition, Dropped, Field, Fields, Function, Holder,
    Kind as DefinitionKind, Link, LinkKind, Links, Moment, Results, Spot, Summary, Terraform,
    Version, Wanted, file_stems, name_hash, names_in,
};

use std::{borrow::Cow, path::Path};

use memchr::memchr_iter;
use xfmt_format::{MistakeFinder, Parsed};
use xfmt_syntax::{Grammar, Kind, Span, Syntax};

use crate::{
    component::{Scripts, Surroundings},
    curly::{Curly, Input},
    go::Go,
    luau::Luau,
    python::Python,
    security::Secrets,
    shell::Shell,
    summary::Summarizer,
    swift::Swift,
    text::{LastLine, Text},
    token::Tokens,
};

/// What to tell about a mistake. Most rules always say the same.
pub type Message = Cow<'static, str>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule: Rule,
    pub offset: usize,
    pub message: Message,
    pub fix: Option<Fix>,
}

impl Finding {
    pub(crate) fn new(rule: Rule, offset: usize, message: impl Into<Message>) -> Self {
        Self {
            rule,
            offset,
            message: message.into(),
            fix: None,
        }
    }
}

#[derive(Default)]
pub struct Linter {
    pub limits: Limits,
    /// Whether actions and images need a hash, and not only a version.
    pub pins_by_hash: bool,
    /// Whether every function needs types for its parameters and what it returns.
    pub requires_types: bool,
    tokens: Tokens,
    python: Python,
    curly: Curly,
    go: Go,
    luau: Luau,
    mistakes: MistakeFinder,
    scripts: Scripts,
    secrets: Secrets,
    shell: Shell,
    summarizer: Summarizer,
    swift: Swift,
    summary: Option<Summary>,
}

impl Linter {
    /// Makes a linter for the files in a folder. The rules go by the path of a file from there.
    pub fn of_folder(root: &Path) -> Self {
        let mut linter = Self::default();
        root.clone_into(&mut linter.luau.settings.base);
        root.clone_into(&mut linter.python.project.base);
        root.clone_into(&mut linter.curly.compilers.base);
        root.clone_into(&mut linter.curly.test_modules.base);
        root.clone_into(&mut linter.curly.variants.base);
        linter
    }

    pub fn lint(
        &mut self,
        path: &Path,
        syntax: &Syntax,
        source: &[u8],
        spans: &[Span],
        findings: &mut Vec<Finding>,
    ) {
        self.lint_read(path, syntax, source, spans, None, findings);
    }

    /// Notes in each summary what a Go or Rust file imports too.
    pub fn read_imports(&mut self, is_wanted: bool) {
        self.summarizer.reads_imports = is_wanted;
    }

    /// Lints a source that a formatter may have read already.
    pub fn lint_read(
        &mut self,
        path: &Path,
        syntax: &Syntax,
        source: &[u8],
        spans: &[Span],
        parsed: Option<Parsed>,
        findings: &mut Vec<Finding>,
    ) {
        findings.clear();
        self.summary = None;
        if let Grammar::Component(framework) = syntax.grammar {
            self.scripts(path, framework, source, findings);
        } else if syntax.name == "Shell" && self.shell.read(source) {
            let comments = std::mem::take(&mut self.shell.comments);
            self.code(path, syntax, source, &comments, None, findings);
            self.shell.comments = comments;
            self.shell.check(path, source, findings);
        } else if syntax.name == "YAML" && infra::is_workflow(path) {
            let mut comments = spans.to_vec();
            infra::check_scripts(path, source, &mut self.shell, &mut comments, findings);
            self.code(path, syntax, source, &comments, None, findings);
        } else if syntax.name == "YAML" {
            let mut comments = spans.to_vec();
            infra::embedded_comments(path, source, &mut self.shell, &mut comments);
            self.code(path, syntax, source, &comments, None, findings);
        } else {
            self.code(path, syntax, source, spans, None, findings);
        }
        if path.file_name().is_some_and(|name| name == "package.json") {
            infra::check_package(source, spans, &mut self.shell, findings);
        }
        if syntax.name == "Swift" {
            let text = Text {
                source,
                spans,
                line: &LastLine::default(),
            };
            let file = parsed.and_then(Parsed::swift);
            self.swift.check(path, text, file, findings);
            fix::keep_marked_code(&text, findings);
        }
        if let Grammar::Lua(dialect) = syntax.grammar {
            let text = Text {
                source,
                spans,
                line: &LastLine::default(),
            };
            let file = parsed.and_then(Parsed::luau);
            let limits = self.limits;
            self.luau.check(path, text, dialect, file, limits, findings);
        }
        if syntax.name == "Go" {
            let file = parsed.and_then(Parsed::go);
            let dropped = self.go.check(path, source, file, self.limits, findings);
            if let Some(summary) = &mut self.summary {
                summary.results.dropped = dropped;
            }
        }
        security::allow_breach_checks(source, findings);
        self.secrets.check(path, source, findings);
        findings.sort_by_key(|finding| finding.offset);
    }

    fn code(
        &mut self,
        path: &Path,
        syntax: &Syntax,
        source: &[u8],
        spans: &[Span],
        surroundings: Option<&Surroundings>,
        findings: &mut Vec<Finding>,
    ) {
        comments_and_length(syntax, source, spans, self.limits.file_lines, findings);
        let is_data = matches!(syntax.grammar, Grammar::Json(_)) || syntax.name == "CSS";
        if is_data && !shape::may_have_conflict(source) {
            data::check(&mut self.mistakes, syntax, source, findings);
            return;
        }
        self.tokens.read(syntax, source, spans);
        banned::check(path, syntax, source, &mut self.tokens, findings);
        let layout = Text {
            source,
            spans,
            line: &LastLine::default(),
        };
        shape::check(path, syntax, source, &self.tokens, findings);
        security::check(path, syntax, source, &self.tokens, findings);
        let pins = infra::Pins {
            by_hash: self.pins_by_hash,
        };
        infra::check(
            path,
            syntax,
            source,
            &self.tokens.list,
            &mut self.shell,
            pins,
            findings,
        );
        proof::check(path, syntax, source, &self.tokens, findings);
        let project = &mut self.python.project;
        workaround::check(path, syntax, source, &self.tokens, project, findings);
        if syntax.name == "Python" {
            self.python.limits = self.limits;
            self.python.requires_types = self.requires_types;
            self.python.check(path, layout, &mut self.tokens, findings);
        } else {
            self.curly.requires_types = self.requires_types;
            self.sizes(path, syntax, source, findings);
            let input = Input {
                path,
                syntax,
                source,
                layout,
                surroundings,
            };
            self.curly.check(&input, &mut self.tokens, findings);
        }
        data::check(&mut self.mistakes, syntax, source, findings);
        fix::keep_marked_code(&layout, findings);
        self.summarize(path, syntax, source, surroundings);
    }

    /// Takes what the rest of a run has to know about the text that was read last, if it is code.
    pub fn take_summary(&mut self) -> Option<Summary> {
        self.summary.take().map(Summary::without_spare_room)
    }

    /// Reads a text only to sum it up.
    pub fn read(&mut self, path: &Path, syntax: &Syntax, source: &[u8], spans: &[Span]) {
        self.summary = None;
        if let Grammar::Component(framework) = syntax.grammar {
            self.read_scripts(path, framework, source);
        } else {
            self.tokens.read(syntax, source, spans);
            self.summarize(path, syntax, source, None);
        }
    }

    fn summarize(
        &mut self,
        path: &Path,
        syntax: &Syntax,
        source: &[u8],
        surroundings: Option<&Surroundings>,
    ) {
        let script = summary::Script {
            path,
            syntax,
            source,
            start: Spot::after(surroundings.map_or(b"", |around| around.before)),
        };
        let summary = self.summary.get_or_insert_default();
        self.summarizer.read(script, &mut self.tokens, summary);
    }

    fn sizes(&mut self, path: &Path, syntax: &Syntax, source: &[u8], findings: &mut Vec<Finding>) {
        let known = findings.len();
        functions::check(
            path,
            syntax,
            source,
            &self.tokens.list,
            self.limits,
            findings,
        );
        let is_of_function =
            |finding: &Finding| matches!(finding.rule, Rule::FunctionLength | Rule::ParameterCount);
        if findings[known..].iter().any(is_of_function) && self.curly.test_modules.contain(path) {
            findings.retain(|finding| !is_of_function(finding));
        }
    }
}

fn comments_and_length(
    syntax: &Syntax,
    source: &[u8],
    spans: &[Span],
    most_lines: usize,
    findings: &mut Vec<Finding>,
) {
    let mut in_header = true;
    let mut in_script_metadata = false;
    let mut go_docs = comment::GoDocs::default();
    let mut previous_end = 0;
    for span in spans {
        let gap = &source[previous_end..span.start];
        in_header &= gap.iter().all(u8::is_ascii_whitespace);
        previous_end = span.end;
        if span.kind == Kind::String {
            in_header = false;
            continue;
        }
        if syntax.name == "Go" && go_docs.contain(source, span.end) {
            continue;
        }
        let text = String::from_utf8_lossy(&source[span.start..span.end]);
        if text.trim_end() == "# /// script" {
            in_script_metadata = true;
            continue;
        }
        if in_script_metadata {
            in_script_metadata = text.trim_end() != "# ///";
            continue;
        }
        let Some((rule, message)) = comment::judge(syntax, &text, in_header, span.start) else {
            continue;
        };
        findings.push(Finding::new(rule, span.start, message));
    }
    if syntax.line_limit_applies {
        let lines = memchr_iter(b'\n', source).count();
        if lines > most_lines {
            let message = format!(
                "{lines} lines, over the limit of {most_lines}. Split the file by responsibility."
            );
            findings.push(Finding::new(Rule::FileLength, 0, message));
        }
    }
}
