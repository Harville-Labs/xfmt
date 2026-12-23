use std::{ops::Range, path::Path};

use memchr::memmem;

use crate::{Finding, Rule};

use super::{
    image::{MOVING, is_moving},
    lines::{Line, indent, lines},
};

const INJECTED: &str = "Anyone can write this text, and the shell runs what is in it. Put it in `env:`, and use the variable in quotes: `\"$TITLE\"`.";
const UNTRUSTED: &str = "This gives code from any pull request the secrets of this repository. Run it on `pull_request`, or put the job behind an `environment` with reviewers.";
const BRANCH: &str = "This action changes without a change here, and it runs with the token of this repository. Name a commit, or a released version.";
const BRANCHES: &[&[u8]] = &[b"main", b"master", b"develop", b"HEAD"];

/// Actions that are only published on a branch.
const BRANCH_ONLY: &[&[u8]] = &[b"dtolnay/rust-toolchain", b"google/oss-fuzz/"];
const IGNORED: &[u8] = b"zizmor: ignore";
const EVENT: &[u8] = b"github.event.";
const FREE_TEXT: &[&[u8]] = &[
    b".title",
    b".body",
    b".message",
    b".head.ref",
    b".head.label",
    b".head_branch",
    b".head.repo.default_branch",
    b".page_name",
    b".author.name",
    b".author.email",
    b".committer.name",
    b".committer.email",
];
const PULL_REQUEST_CODE: &[&[u8]] = &[
    b"github.event.pull_request.head.",
    b"github.head_ref",
    b"refs/pull/",
];

pub(super) fn is_workflow(path: &Path) -> bool {
    let is_action = path
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case("action"));
    is_action
        || path
            .parent()
            .is_some_and(|folder| folder.ends_with(".github/workflows"))
}

pub(super) fn check(source: &[u8], findings: &mut Vec<Finding>) {
    let mut script_indent = None;
    let has_ignored = holds(source, IGNORED);
    let has_secrets = runs_with_secrets(source);
    for (start, line) in lines(source) {
        if let Some(outer) = script_indent {
            if line.trim_ascii().is_empty() || indent(line) > outer {
                check_script(line, start, findings);
                continue;
            }
            script_indent = None;
        }
        if has_ignored && holds(line, IGNORED) {
            continue;
        }
        let Some(line) = Line::read(start, line) else {
            continue;
        };
        let value = line.plain();
        match line.key {
            b"run" | b"script" if value.starts_with(b"|") || value.starts_with(b">") => {
                script_indent = Some(line.indent);
            }
            b"run" | b"script" => check_script(line.value, line.value_offset, findings),
            b"uses" => check_action(value, line.value_offset, findings),
            b"image" | b"container" if is_moving(value) => {
                findings.push(Finding::new(
                    Rule::UnpinnedVersion,
                    line.value_offset,
                    MOVING,
                ));
            }
            b"ref" if has_secrets && holds_any(value, PULL_REQUEST_CODE) => {
                findings.push(Finding::new(
                    Rule::UntrustedCheckout,
                    line.value_offset,
                    UNTRUSTED,
                ));
            }
            _ => {}
        }
    }
}

/// Whether pull requests from strangers start the workflow with its secrets, and no person has to
/// agree first.
fn runs_with_secrets(source: &[u8]) -> bool {
    const TRIGGER: &[u8] = b"pull_request_target";
    let is_trigger = |line: &[u8]| {
        let line = without_dash(line.trim_ascii());
        line.starts_with(TRIGGER) || (line.starts_with(b"on:") && holds(line, TRIGGER))
    };
    holds(source, TRIGGER)
        && !holds(source, b"environment:")
        && lines(source).any(|(_, line)| is_trigger(line))
}

fn without_dash(line: &[u8]) -> &[u8] {
    line.strip_prefix(b"- ").unwrap_or(line)
}

fn check_action(action: &[u8], offset: usize, findings: &mut Vec<Finding>) {
    if let Some(image) = action.strip_prefix(b"docker://") {
        if is_moving(image) {
            findings.push(Finding::new(Rule::UnpinnedVersion, offset, MOVING));
        }
        return;
    }
    let Some(at) = memchr::memchr(b'@', action) else {
        return;
    };
    let (name, version) = (&action[..at], &action[at + 1..]);
    let is_known = BRANCH_ONLY.iter().any(|known| name.starts_with(known));
    let is_shared_workflow = holds(name, b"/.github/workflows/");
    if BRANCHES.contains(&version) && !is_known && !is_shared_workflow {
        findings.push(Finding::new(Rule::UnpinnedVersion, offset, BRANCH));
    }
}

fn check_script(text: &[u8], offset: usize, findings: &mut Vec<Finding>) {
    let mut from = 0;
    while let Some(open) = memmem::find(&text[from..], b"${{") {
        let start = from + open;
        let Some(length) = memmem::find(&text[start..], b"}}") else {
            return;
        };
        if is_free_text(text, start + 3..start + length) {
            findings.push(Finding::new(Rule::ShellInjection, offset + start, INJECTED));
        }
        from = start + length + 2;
    }
}

/// Whether the expression puts in text that anyone can choose, and not a comparison with it.
fn is_free_text(text: &[u8], expression: Range<usize>) -> bool {
    let expression = &text[expression];
    let decides = [
        &b"=="[..],
        b"!=",
        b"contains(",
        b"startsWith(",
        b"endsWith(",
    ];
    if holds_any(expression, &decides) {
        return false;
    }
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || b"._-*[]".contains(byte);
    expression.split(|byte| !is_name(byte)).any(|name| {
        name == b"github.head_ref"
            || (name.starts_with(EVENT) && FREE_TEXT.iter().any(|end| name.ends_with(end)))
    })
}

fn holds(text: &[u8], part: &[u8]) -> bool {
    memmem::find(text, part).is_some()
}

fn holds_any(text: &[u8], parts: &[&[u8]]) -> bool {
    parts.iter().any(|part| holds(text, part))
}
