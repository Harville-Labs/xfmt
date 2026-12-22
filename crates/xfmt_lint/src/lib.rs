mod banned;
mod comment;
mod nesting;
mod place;
mod shape;
mod token;

use std::path::Path;

use memchr::memchr_iter;
use xfmt_syntax::{Kind, Span, Syntax};

use crate::token::{Token, tokenize};

const MAX_LINES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Comment,
    Suppression,
    FileLength,
    Nesting,
    SwallowedError,
    BroadCatch,
    Placeholder,
    Debug,
    SkippedTest,
    UntypedEscape,
    ScatteredEnvironment,
    MergeConflict,
}

impl Rule {
    pub fn name(self) -> &'static str {
        match self {
            Self::Comment => "comment",
            Self::Suppression => "suppression",
            Self::FileLength => "file-length",
            Self::Nesting => "nesting",
            Self::SwallowedError => "swallowed-error",
            Self::BroadCatch => "broad-catch",
            Self::Placeholder => "placeholder",
            Self::Debug => "debug",
            Self::SkippedTest => "skipped-test",
            Self::UntypedEscape => "untyped-escape",
            Self::ScatteredEnvironment => "scattered-environment",
            Self::MergeConflict => "merge-conflict",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule: Rule,
    pub offset: usize,
    pub message: String,
}

#[derive(Default)]
pub struct Linter {
    tokens: Vec<Token>,
}

impl Linter {
    pub fn lint(
        &mut self,
        path: &Path,
        syntax: &Syntax,
        source: &[u8],
        spans: &[Span],
        findings: &mut Vec<Finding>,
    ) {
        findings.clear();
        comments_and_length(syntax, source, spans, findings);
        tokenize(source, spans, &mut self.tokens);
        banned::check(path, syntax, source, &self.tokens, findings);
        nesting::check(syntax, source, &self.tokens, findings);
        shape::check(syntax, source, &self.tokens, findings);
        findings.sort_by_key(|finding| finding.offset);
    }
}

fn comments_and_length(
    syntax: &Syntax,
    source: &[u8],
    spans: &[Span],
    findings: &mut Vec<Finding>,
) {
    let mut in_header = true;
    let mut in_script_metadata = false;
    let mut previous_end = 0;
    for span in spans {
        let gap = &source[previous_end..span.start];
        in_header &= gap.iter().all(u8::is_ascii_whitespace);
        previous_end = span.end;
        if span.kind == Kind::String {
            in_header = false;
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
        if syntax.name == "Go" && comment::documents_go_api(&source[span.end..]) {
            continue;
        }
        let Some((rule, message)) = comment::judge(syntax, &text, in_header, span.start) else {
            continue;
        };
        findings.push(Finding {
            rule,
            offset: span.start,
            message: message.to_owned(),
        });
    }
    if syntax.line_limit_applies {
        let lines = memchr_iter(b'\n', source).count();
        if lines > MAX_LINES {
            findings.push(Finding {
                rule: Rule::FileLength,
                offset: 0,
                message: format!(
                    "{lines} lines, over the limit of {MAX_LINES}. Split the file by responsibility."
                ),
            });
        }
    }
}
