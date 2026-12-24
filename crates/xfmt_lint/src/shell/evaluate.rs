//! Finds text that a script runs as code.

use memchr::memmem;

use super::{Code, Form, Names, name_length};
use crate::{Finding, Rule};

const MESSAGE: &str = "This runs text as code, so a value in it can run any command. Call the command itself, or keep it in an array: `command=(git clone \"$url\")` and `\"${command[@]}\"`.";
/// What generated scripts say about where they come from.
const GENERATORS: &[&[u8]] = &[
    b"GNU Autoconf",
    b"GNU Libtool",
    b"ltmain.sh",
    b"DEFAULT_JVM_OPTS",
];

pub(super) fn check(code: &Code, names: &Names, findings: &mut Vec<Finding>) {
    let is_eval = |name: &[u8]| name == b"eval";
    let mut evals = code
        .commands
        .iter()
        .filter(|command| command.form == Form::Simple && is_eval(code.name(command)))
        .peekable();
    if evals.peek().is_none() || is_generated(code.source) {
        return;
    }
    for command in evals {
        let arguments = code.arguments(command);
        let changes_shell = arguments
            .get(1)
            .is_some_and(|word| changes_shell(code.text(word)));
        let is_open = arguments
            .iter()
            .skip(1)
            .any(|word| holds_open_value(code.text(word), names));
        if is_open && !changes_shell {
            findings.push(Finding::new(Rule::DynamicCode, command.start, MESSAGE));
        }
    }
}

fn is_generated(source: &[u8]) -> bool {
    GENERATORS
        .iter()
        .any(|generator| memmem::find(source, generator).is_some())
}

/// Whether the text is `set -- $options` with the quoted output of `getopt`, or `exec 3>&-` with a
/// number from a variable, which old shells need `eval` for.
fn changes_shell(text: &[u8]) -> bool {
    let text = text.strip_prefix(b"\"").unwrap_or(text);
    let is_redirection =
        text.starts_with(b"exec ") && text.iter().any(|byte| matches!(byte, b'<' | b'>'));
    text == b"set" || text.starts_with(b"set -- ") || is_redirection
}

/// Whether the shell puts a variable into the text that isn't one of the script's own fixed texts.
/// The output of a command, as in `eval "$(ssh-agent)"`, is meant to be run. The name of a variable
/// to read or set, as in `eval "$name=\$value"`, can't be written in another way in `sh`.
fn holds_open_value(text: &[u8], names: &Names) -> bool {
    let mut is_quoted = false;
    let mut at = 0;
    while let Some(&byte) = text.get(at) {
        match byte {
            b'\\' => at += 1,
            b'"' => is_quoted = !is_quoted,
            b'\'' if !is_quoted => match memchr::memchr(b'\'', &text[at + 1..]) {
                Some(length) => at += length + 1,
                None => return false,
            },
            b'`' => match memchr::memchr(b'`', &text[at + 1..]) {
                Some(length) => at += length + 1,
                None => return false,
            },
            b'$' if text.get(at + 1) == Some(&b'(') => at = substitution_end(text, at + 1),
            b'$' => {
                let (name, end) = variable(text, at + 1);
                let is_name = is_indirect(&text[..at]) || is_target(text, at, end);
                if is_open(name, names) && !is_name {
                    return true;
                }
                at = end.max(at + 1) - 1;
            }
            _ => {}
        }
        at += 1;
    }
    false
}

/// The name of the variable that is read here, and where the read ends.
fn variable(text: &[u8], start: usize) -> (&[u8], usize) {
    let is_braced = text.get(start) == Some(&b'{');
    let from = start + usize::from(is_braced);
    let rest = text.get(from..).unwrap_or_default();
    let length = match rest.first() {
        Some(b'?' | b'#' | b'$' | b'!' | b'@' | b'*' | b'0'..=b'9') => 1,
        _ => name_length(rest),
    };
    let end = if is_braced {
        memchr::memchr(b'}', rest).map_or(text.len(), |close| from + close + 1)
    } else {
        from + length
    };
    (&rest[..length], end)
}

fn is_open(name: &[u8], names: &Names) -> bool {
    match name {
        b"" | b"?" | b"#" | b"$" | b"!" | b"0" => false,
        [b'@' | b'*' | b'1'..=b'9'] => true,
        _ => !names.is_own_text(name),
    }
}

/// Whether the text before a variable reads the one that it names, as in `\$$name`.
fn is_indirect(before: &[u8]) -> bool {
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    let prefix = before.iter().rev().take_while(|byte| is_name(byte)).count();
    let before = &before[..before.len() - prefix];
    let before = before.strip_suffix(b"{").unwrap_or(before);
    before.ends_with(b"\\$")
}

/// Whether the variable is part of a name that the text sets, as in `$name=1`.
fn is_target(text: &[u8], start: usize, end: usize) -> bool {
    let word = text[..start]
        .iter()
        .rposition(|byte| byte.is_ascii_whitespace() || matches!(byte, b'"' | b';'));
    let before = &text[word.map_or(0, |space| space + 1)..start];
    let after = text.get(end..).unwrap_or_default();
    let after = &after[name_length(after)..];
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    before.iter().all(is_name) && after.strip_prefix(b"+").unwrap_or(after).starts_with(b"=")
}

fn substitution_end(text: &[u8], open: usize) -> usize {
    let mut depth = 0usize;
    for (index, byte) in text.iter().enumerate().skip(open) {
        match byte {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return index;
        }
    }
    text.len()
}
