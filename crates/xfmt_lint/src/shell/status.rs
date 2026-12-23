use super::{Code, Command, Link, Place, assigned};
use crate::{Finding, Rule};

const FOLDER: &str = "If this fails, the next commands run in the wrong folder. Add `|| exit 1`, or `set -e` at the top.";
const MASKED: &str = "This hides a failure of the command from `set -e`. Declare the name first, then set it on a line of its own.";

/// Commands that fail only if the machine is broken.
const RELIABLE: &[&[u8]] = &[
    b"basename",
    b"date",
    b"dirname",
    b"echo",
    b"hostname",
    b"id",
    b"nproc",
    b"printf",
    b"pwd",
    b"tput",
    b"uname",
    b"whoami",
];

pub(super) fn check(code: &Code, findings: &mut Vec<Finding>) {
    let stops_on_failure = code.stops_on_failure();
    let is_program = code.source.starts_with(b"#!");
    for command in code.commands {
        if stops_on_failure {
            masked(code, command, findings);
        } else if is_program {
            unchecked_folder(code, command, findings);
        }
    }
}

fn unchecked_folder(code: &Code, command: &Command, findings: &mut Vec<Finding>) {
    let is_checked = command.before != Link::None && command.before != Link::Pipe
        || command.after != Link::None
        || command.is_negated
        || command.statement == code.ends[command.block]
        || matches!(command.place, Place::If | Place::Loop);
    if is_checked || !matches!(code.name(command), b"cd" | b"pushd") {
        return;
    }
    let arguments = code.arguments(command);
    let Some(target) = arguments.get(1).map(|word| code.text(word)) else {
        return;
    };
    if !surely_exists(target) {
        findings.push(Finding::new(Rule::UncheckedCd, command.start, FOLDER));
    }
}

/// Whether a folder is there whenever the script runs, such as the script's own.
fn surely_exists(folder: &[u8]) -> bool {
    let has = |part: &[u8]| memchr::memmem::find(folder, part).is_some();
    let is_above = |part: &[u8]| matches!(part, b"" | b"..");
    has(b"dirname")
        || has(b"${0%")
        || has(b"BASH_SOURCE")
        || matches!(folder, b"-" | b"~" | b"~/" | b"$HOME" | b"\"$HOME\"")
        || folder.split(|&byte| byte == b'/').all(is_above)
}

fn masked(code: &Code, command: &Command, findings: &mut Vec<Finding>) {
    if !matches!(
        code.name(command),
        b"local" | b"declare" | b"typeset" | b"export" | b"readonly"
    ) {
        return;
    }
    for word in &code.words[command.words.clone()] {
        let Some((_, value)) = assigned(code.text(word)) else {
            continue;
        };
        let value = value.strip_prefix(b"\"").unwrap_or(value);
        let Some(inner) = value
            .strip_prefix(b"$(")
            .or_else(|| value.strip_prefix(b"`"))
        else {
            continue;
        };
        let inner = inner.trim_ascii_start();
        let name = inner
            .split(|byte| matches!(byte, b' ' | b'\n' | b')' | b'`'))
            .next();
        let handles_failure = memchr::memmem::find(inner, b"||").is_some();
        let folder = inner.strip_prefix(b"cd ").unwrap_or_default();
        let folder = folder.split(|&byte| byte == b' ').next();
        let only_changes_folder =
            folder.is_some_and(|folder| !folder.is_empty() && surely_exists(folder));
        if only_changes_folder
            || inner.starts_with(b"(")
            || handles_failure
            || name.is_some_and(|name| RELIABLE.contains(&name))
        {
            continue;
        }
        findings.push(Finding::new(Rule::MaskedFailure, word.start, MASKED));
    }
}
