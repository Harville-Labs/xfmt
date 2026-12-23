//! Finds values that a script reads too early, too late, under a wrong name or as a pattern.

use super::{Code, Command, Form, Link, Names, name_length};
use crate::{Finding, Rule};

const EARLY: &str = "The shell reads this when it sets the trap, not when the trap runs. Put the command in single quotes.";
const RESET: &str = "This is the status of the `echo` or `printf` above, not of the command before it. Save `$?` first, or test the command itself.";
const PATTERN: &str =
    "A `%` or `\\` in this value changes the output. Write `printf '%s\\n' \"$value\"`.";

const PRINTERS: &[&[u8]] = &[b"echo", b"printf"];
/// Values that only make sense at the moment when a trap runs.
const MOMENTARY: &[&[u8]] = &[b"?", b"LINENO", b"BASH_COMMAND"];

/// A variable that the shell replaces in a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Read<'a> {
    name: &'a [u8],
    at: usize,
    /// It has a default or another operation, so the script expects that it may be missing.
    is_guarded: bool,
}

pub(super) fn check(code: &Code, names: &Names, findings: &mut Vec<Finding>) {
    let finds_typos = names.are_complete(code);
    for (index, command) in code.commands.iter().enumerate() {
        if command.form == Form::Simple {
            match code.name(command) {
                b"trap" => early(code, names, command, findings),
                b"printf" => patterns(code, names, command, findings),
                _ => {}
            }
        }
        let before = index.checked_sub(1).map(|index| &code.commands[index]);
        if let Some(before) = before {
            reset(code, before, command, findings);
        }
        if finds_typos {
            typos(code, names, command, findings);
        }
    }
}

fn early(code: &Code, names: &Names, trap: &Command, findings: &mut Vec<Finding>) {
    let arguments = code.arguments(trap);
    let Some(action) = arguments.get(1).filter(|_| arguments.len() > 2) else {
        return;
    };
    let text = code.text(action);
    let is_early = reads(text).iter().any(|read| {
        MOMENTARY.contains(&read.name)
            || (trap.block == 0 && names.is_set_after(read.name, trap.start))
    });
    if is_early && text.starts_with(b"\"") {
        findings.push(Finding::new(Rule::EarlyExpansion, action.start, EARLY));
    }
}

fn reset(code: &Code, before: &Command, command: &Command, findings: &mut Vec<Finding>) {
    let words = &code.words[before.words.clone()];
    let is_printer = before.form == Form::Simple
        && PRINTERS.contains(&code.name(before))
        && !matches!(before.before, Link::And | Link::Pipe)
        && before.after == Link::None
        && words.iter().all(|word| !word.is_target);
    let Some(end) = words.last().map(|word| word.end).filter(|_| is_printer) else {
        return;
    };
    let between = code.source.get(end..command.start).unwrap_or_default();
    let is_test = matches!(command.form, Form::Test | Form::Arithmetic)
        || matches!(code.name(command), b"[" | b"test");
    let is_next = between
        .split(|byte| byte.is_ascii_whitespace() || *byte == b';')
        .all(|word| matches!(word, b"" | b"if" | b"!"));
    if !is_test || !is_next {
        return;
    }
    for word in &code.words[command.words.clone()] {
        let status = reads(code.text(word))
            .into_iter()
            .find(|read| read.name == b"?");
        if let Some(status) = status {
            findings.push(Finding::new(
                Rule::LostStatus,
                word.start + status.at,
                RESET,
            ));
            return;
        }
    }
}

fn patterns(code: &Code, names: &Names, command: &Command, findings: &mut Vec<Finding>) {
    let arguments = code.arguments(command);
    let mut arguments = arguments.iter().skip(1);
    let mut format = arguments.next();
    if format.is_some_and(|word| code.text(word) == b"-v") {
        format = arguments.nth(1);
    }
    if format.is_some_and(|word| code.text(word) == b"--") {
        format = arguments.next();
    }
    let Some(format) = format.filter(|_| arguments.next().is_none()) else {
        return;
    };
    let is_open = |read: &Read| match read.name {
        b"0" => false,
        [b'1'..=b'9', ..] => true,
        name => names.is_computed(name),
    };
    if reads(code.text(format)).iter().any(is_open) {
        findings.push(Finding::new(Rule::FormatArguments, format.start, PATTERN));
    }
}

fn typos(code: &Code, names: &Names, command: &Command, findings: &mut Vec<Finding>) {
    for word in &code.words[command.words.clone()] {
        for read in reads(code.text(word)) {
            if read.is_guarded || !names.is_never_set(code.source, read.name) {
                continue;
            }
            if let Some(meant) = names.similar(read.name) {
                let name = String::from_utf8_lossy(read.name);
                let meant = String::from_utf8_lossy(meant);
                let message = format!("Nothing sets `{name}`. Did you mean `{meant}`?");
                findings.push(Finding::new(
                    Rule::UndefinedName,
                    word.start + read.at,
                    message,
                ));
            }
        }
    }
}

/// Finds the variables in a word up to its first `$(...)`, whose commands are read on their own.
fn reads(word: &[u8]) -> Vec<Read<'_>> {
    let mut reads = Vec::new();
    let mut is_quoted = false;
    let mut at = 0;
    while let Some(&byte) = word.get(at) {
        match byte {
            b'\\' => at += 1,
            b'"' => is_quoted = !is_quoted,
            b'\'' if !is_quoted => match memchr::memchr(b'\'', &word[at + 1..]) {
                Some(length) => at += length + 1,
                None => break,
            },
            b'`' => break,
            b'$' if word.get(at + 1) == Some(&b'(') => break,
            b'$' => reads.extend(read(word, at)),
            _ => {}
        }
        at += 1;
    }
    reads
}

fn read(word: &[u8], at: usize) -> Option<Read<'_>> {
    let text = &word[at + 1..];
    let is_braced = text.starts_with(b"{");
    let text = &text[usize::from(is_braced)..];
    let length = match text.first()? {
        b'?' | b'0'..=b'9' => 1,
        _ => name_length(text),
    };
    let rest = text.get(length);
    (length > 0).then(|| Read {
        name: &text[..length],
        at,
        is_guarded: is_braced && rest != Some(&b'}'),
    })
}
