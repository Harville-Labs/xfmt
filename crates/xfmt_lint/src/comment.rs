use std::sync::LazyLock;

use aho_corasick::packed::Searcher;
use memchr::{memchr, memmem::Finder};
use xfmt_syntax::{Grammar, Kind, Span, Syntax};

use crate::Rule;

const COMMENT: &str =
    "Delete this comment. If the code needs it, rename, extract, or add a type or test instead.";
const SUPPRESSION: &str = "Fix the code this silences, then delete the suppression.";

const SUPPRESSIONS: &[&str] = &[
    "noqa",
    "type: ignore",
    "ty: ignore",
    "pyright: ignore",
    "pylint:",
    "ruff: ",
    "eslint-disable",
    "@ts-ignore",
    "@ts-expect-error",
    "@ts-nocheck",
    "biome-ignore",
    "svelte-ignore",
    "NOLINT",
    "nolint",
    "shellcheck disable",
    "swiftlint:disable",
    "nosemgrep",
    "gitleaks:allow",
];

const DIRECTIVES: &[&str] = &[
    "!",
    "go:",
    "+build",
    "syntax=",
    "escape=",
    "yaml-language-server:",
    "swift-tools-version",
    "prettier-ignore",
    "swift-format-ignore",
    "@vue-ignore",
    "@vitest-environment",
    "@__PURE__",
    "#__PURE__",
    "-*- coding",
    "/ <reference",
    "renovate:",
    "{\"$",
    "pragma: no cover",
    "pragma: no branch",
    "swiftlint:enable",
    "shellcheck source=",
    "shellcheck source-path=",
    "shellcheck shell=",
];

const LICENSE_MARKERS: &[&str] = &[
    "copyright",
    "spdx-license-identifier",
    "licensed under",
    "license",
];

pub(crate) fn judge(
    syntax: &Syntax,
    text: &str,
    in_header: bool,
    offset: usize,
) -> Option<(Rule, &'static str)> {
    let body = body(syntax, text);
    if matches!(syntax.grammar, Grammar::Lua(_)) && is_kept_in_lua(text, body) {
        return None;
    }
    if silences(body) {
        return Some((Rule::Suppression, SUPPRESSION));
    }
    let is_shebang = offset == 0 && text.starts_with("#!");
    let is_directive = DIRECTIVES
        .iter()
        .any(|directive| body.starts_with(directive));
    let is_license = in_header && names_a_license(body);
    let is_pin = syntax.name == "YAML" && is_version(body);
    let kept = is_shebang
        || is_pin
        || is_conditional(text, body)
        || is_directive
        || is_license
        || is_doc(text)
        || links_a_constraint(body);
    (!kept).then_some((Rule::Comment, COMMENT))
}

fn names_a_license(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    LICENSE_MARKERS.iter().any(|marker| lower.contains(marker))
}

/// The spans of a text without the comments about its license at the start.
pub(crate) fn after_license<'a>(source: &[u8], spans: &'a [Span]) -> &'a [Span] {
    let mut end = 0;
    let header = spans.iter().take_while(|span| {
        let is_next = source[end..span.start].iter().all(u8::is_ascii_whitespace);
        end = span.end;
        is_next && span.kind != Kind::String
    });
    let is_license =
        |span: &Span| names_a_license(&String::from_utf8_lossy(&source[span.start..span.end]));
    let last = header
        .enumerate()
        .filter(|(_, span)| is_license(span))
        .last();
    &spans[last.map_or(0, |(index, _)| index + 1)..]
}

/// Whether an HTML comment is one of the `<!--[if mso]>` blocks that Outlook runs as markup.
fn is_conditional(text: &str, body: &str) -> bool {
    text.starts_with("<!--") && (body.starts_with("[if ") || body.starts_with("<![endif]"))
}

/// Whether a comment is only a version, such as the `# v4.2.0` after the hash of a GitHub action.
/// Dependabot and Renovate read it and keep it up to date.
fn is_version(body: &str) -> bool {
    let numbers = body.trim_end();
    let numbers = numbers.strip_prefix('v').unwrap_or(numbers);
    let mut parts = numbers.split('.');
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    parts.all(is_number) && (body.starts_with('v') || numbers.contains('.'))
}

/// Whether a comment turns off a linter, or a type checker, for the code around it.
pub(crate) fn silences(text: &str) -> bool {
    static SEARCHER: LazyLock<Option<Searcher>> = LazyLock::new(|| Searcher::new(SUPPRESSIONS));
    let is_named = |marker: &&str| text.contains(*marker);
    match &*SEARCHER {
        Some(searcher) => searcher.find(text).is_some() || disables_shellcheck(text),
        None => SUPPRESSIONS.iter().any(is_named) || disables_shellcheck(text),
    }
}

/// Whether a ShellCheck directive turns a check off after its other settings, such as the shell.
fn disables_shellcheck(text: &str) -> bool {
    static NAME: LazyLock<Finder> = LazyLock::new(|| Finder::new("shellcheck "));
    NAME.find(text.as_bytes())
        .is_some_and(|start| text[start..].contains("disable="))
}

fn body<'a>(syntax: &Syntax, text: &'a str) -> &'a str {
    let openers = syntax.blocks.iter().map(|block| block.open);
    openers
        .chain(syntax.line_comments.iter().copied())
        .find_map(|open| text.strip_prefix(open))
        .unwrap_or(text)
        .trim_start()
}

fn is_doc(text: &str) -> bool {
    let is_line_doc = text.starts_with("///") && !text.starts_with("////");
    let is_block_doc = text.starts_with("/**") && !text.starts_with("/***") && text != "/**/";
    is_line_doc || is_block_doc || text.starts_with("//!")
}

/// Whether a tool reads a comment in Luau: a mode such as `--!strict`, a setting of `StyLua` or
/// Selene, or the text of `---` and `--[=[`, which becomes documentation.
fn is_kept_in_lua(text: &str, body: &str) -> bool {
    let is_line_doc = text.starts_with("---") && !text.starts_with("----");
    let is_setting = ["!", "selene:", "stylua:"]
        .iter()
        .any(|start| body.starts_with(start));
    is_line_doc || is_setting || text.starts_with("--[=[")
}

fn links_a_constraint(body: &str) -> bool {
    static LINK: LazyLock<Finder> = LazyLock::new(|| Finder::new("https://"));
    static RFC: LazyLock<Finder> = LazyLock::new(|| Finder::new("RFC "));
    let bytes = body.as_bytes();
    let is_issue = LINK.find(bytes).is_some()
        && ["/issues/", "/pull/", "/merge_requests/"]
            .iter()
            .any(|path| body.contains(path));
    let mut standards = RFC.find_iter(bytes);
    is_issue || standards.any(|at| bytes.get(at + 4).is_some_and(u8::is_ascii_digit))
}

/// Tells which comments of a Go file are about something that other packages can use.
#[derive(Default)]
pub(crate) struct GoDocs {
    /// Where the code behind the last block of comments starts, and whether it is public.
    last: (usize, bool),
}

impl GoDocs {
    /// Whether the comment that ends at an offset is one. Asked in order.
    pub(crate) fn contain(&mut self, source: &[u8], end: usize) -> bool {
        if end >= self.last.0 {
            self.last = code_after(source, end);
        }
        self.last.1
    }
}

fn code_after(source: &[u8], end: usize) -> (usize, bool) {
    let mut at = end;
    while let Some(newline) = memchr(b'\n', &source[at..]) {
        at += newline + 1;
        let length = memchr(b'\n', &source[at..]).unwrap_or(source.len() - at);
        let line = source[at..at + length].trim_ascii();
        if !line.starts_with(b"//") {
            return (at, is_public_go(line));
        }
    }
    (source.len(), false)
}

fn is_public_go(code: &[u8]) -> bool {
    if code.starts_with(b"package ") {
        return true;
    }
    let declared = [&b"func "[..], b"type ", b"var ", b"const "]
        .iter()
        .find_map(|keyword| code.strip_prefix(*keyword))
        .unwrap_or(code);
    let name = if declared.starts_with(b"(") {
        let receiver = declared
            .iter()
            .position(|&byte| byte == b')')
            .map_or(0, |end| end + 1);
        declared[receiver..].trim_ascii_start()
    } else {
        declared
    };
    name.first().is_some_and(u8::is_ascii_uppercase)
}
