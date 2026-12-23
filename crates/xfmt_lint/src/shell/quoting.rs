use super::{Code, Command, Form, Names, Word, name_length};
use crate::{Finding, Rule};

const LIST: &str =
    "Arguments with spaces fall apart here. Put it in double quotes, as in `\"$@\"`.";
const OPERAND: &str =
    "This test breaks when the value is empty or has spaces. Put it in double quotes.";
const PATH: &str = "This splits at spaces and expands `*`. Put it in double quotes.";
const OUTPUT: &str =
    "The output of this command splits at spaces and expands `*`. Put it in double quotes.";
const ROOT: &str =
    "If the variable is empty, this deletes from the root of the disk. Write `${name:?}`.";

const PRINTERS: &[&[u8]] = &[b"echo", b"printf"];
/// Commands whose argument is a number or a list on purpose.
const TAKES_ANYTHING: &[&[u8]] = &[
    b"echo",
    b"printf",
    b"exit",
    b"return",
    b"shift",
    b"sleep",
    b"kill",
    b"seq",
    b"set",
    b"eval",
    b"wait",
    b"break",
    b"continue",
    b"exec",
    b"trap",
    b"ulimit",
    b"umask",
    b"local",
    b"declare",
    b"typeset",
    b"export",
    b"readonly",
    b"let",
    b"expr",
    b":",
];
const TAKES_PATHS: &[&[u8]] = &[
    b"cd", b"pushd", b"rm", b"mv", b"cp", b"ln", b"mkdir", b"rmdir", b"touch",
];
/// Commands that print one word on every machine.
const ALWAYS_PRINTS: &[&[u8]] = &[b"date", b"id", b"nproc", b"uname", b"whoami"];
const SYSTEM_FOLDERS: &[&[u8]] = &[
    b"", b"*", b"bin", b"boot", b"dev", b"etc", b"home", b"lib", b"opt", b"sbin", b"usr", b"var",
];
const COMPARISONS: &[&[u8]] = &[b"=", b"==", b"!="];
const CHECKS: &[&[u8]] = &[
    b"-n", b"-z", b"-e", b"-f", b"-d", b"-r", b"-w", b"-x", b"-s", b"-L", b"-h",
];

/// A variable that a word starts with.
struct Expansion<'a> {
    name: &'a [u8],
    /// What follows it in the word.
    rest: &'a [u8],
    is_list: bool,
    /// It is `${name:?...}` or the like, so it can't be empty.
    is_guarded: bool,
}

pub(super) fn check(code: &Code, names: &Names, findings: &mut Vec<Finding>) {
    for command in code.commands {
        match command.form {
            Form::Simple => simple(code, names, command, findings),
            Form::Loop => {
                let words = &code.words[command.words.clone()];
                lists(code, names, words.iter().skip(1), findings);
            }
            _ => {}
        }
    }
}

fn simple(code: &Code, names: &Names, command: &Command, findings: &mut Vec<Finding>) {
    let arguments = code.arguments(command);
    let Some((first, arguments)) = arguments.split_first() else {
        return;
    };
    let name = code.text(first);
    if matches!(name, b"[" | b"test") {
        operands(code, names, arguments, findings);
        return;
    }
    if name == b"rm" {
        deletions(code, names, arguments, findings);
    }
    if !PRINTERS.contains(&name) {
        lists(code, names, arguments.iter().copied(), findings);
    }
    if TAKES_ANYTHING.contains(&name) {
        return;
    }
    for word in arguments {
        if TAKES_PATHS.contains(&name) && command_inside(code.text(word)).is_some() {
            findings.push(Finding::new(Rule::UnquotedVariable, word.start, OUTPUT));
        }
        let Some(expansion) = expansion(code.text(word)) else {
            continue;
        };
        let is_path = expansion.rest.starts_with(b"/")
            || (expansion.rest.is_empty()
                && (is_position(expansion.name)
                    || (TAKES_PATHS.contains(&name) && !sounds_like_a_list(expansion.name))));
        if is_path && !expansion.is_list && !names.is_one_word(expansion.name) {
            findings.push(Finding::new(Rule::UnquotedVariable, word.start, PATH));
        }
    }
}

fn lists<'a>(
    code: &Code,
    names: &Names,
    words: impl Iterator<Item = &'a Word>,
    findings: &mut Vec<Finding>,
) {
    for word in words {
        let expansion = expansion(code.text(word));
        let is_split = expansion.is_some_and(|expansion| {
            let holds_list =
                matches!(expansion.name, b"@" | b"*") || names.is_array(expansion.name);
            expansion.is_list && expansion.rest.is_empty() && holds_list
        });
        if is_split {
            findings.push(Finding::new(Rule::UnquotedVariable, word.start, LIST));
        }
    }
}

/// Checks the words of a `[ ... ]`, where a missing word changes what the others mean.
fn operands(code: &Code, names: &Names, words: &[&Word], findings: &mut Vec<Finding>) {
    for (index, word) in words.iter().enumerate() {
        let text = code.text(word);
        let can_be_empty = match (expansion(text), command_inside(text)) {
            (Some(expansion), _) => {
                !names.is_never_empty(expansion.name) && !is_number(expansion.name)
            }
            (None, Some(command)) => !ALWAYS_PRINTS.contains(&command),
            (None, None) => false,
        };
        let next = words
            .get(index + 1)
            .map_or(&b""[..], |next| code.text(next));
        let before = index
            .checked_sub(1)
            .map_or(&b""[..], |index| code.text(words[index]));
        let is_operand = COMPARISONS.contains(&next)
            || COMPARISONS.contains(&before)
            || CHECKS.contains(&before);
        if is_operand && can_be_empty {
            findings.push(Finding::new(Rule::UnquotedVariable, word.start, OPERAND));
        }
    }
}

fn deletions(code: &Code, names: &Names, words: &[&Word], findings: &mut Vec<Finding>) {
    let deletes_folders = words.iter().any(|word| {
        let text = code.text(word);
        text == b"--recursive"
            || (text.starts_with(b"-")
                && !text.starts_with(b"--")
                && text.iter().any(|flag| matches!(flag, b'r' | b'R')))
    });
    for word in words {
        let text = code.text(word);
        let plain: Vec<u8> = text.iter().copied().filter(|&byte| byte != b'"').collect();
        let Some(expansion) = expansion(&plain) else {
            continue;
        };
        let Some(path) = expansion.rest.strip_prefix(b"/") else {
            continue;
        };
        let is_dangerous = SYSTEM_FOLDERS.contains(&path.strip_suffix(b"/").unwrap_or(path))
            && (deletes_folders || path == b"*");
        if is_dangerous && !expansion.is_guarded && !names.is_never_empty(expansion.name) {
            findings.push(Finding::new(Rule::UnsafeDelete, word.start, ROOT));
        }
    }
}

/// Reads the variable without quotes that a word starts with.
fn expansion(word: &[u8]) -> Option<Expansion<'_>> {
    let text = word.strip_prefix(b"$")?;
    if let Some(inner) = text.strip_prefix(b"{") {
        let length = match name_length(inner) {
            0 => inner
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count(),
            length => length,
        };
        let is_all = length == 0 && matches!(inner, [b'@' | b'*', ..]);
        let name = &inner[..length + usize::from(is_all)];
        let after = &inner[name.len()..];
        let end = memchr::memchr(b'}', after)?;
        let operation = &after[..end];
        let is_plain = operation.is_empty()
            || matches!(operation, b"[@]" | b"[*]")
            || operation.starts_with(b":?");
        if name.is_empty() || !is_plain {
            return None;
        }
        return Some(Expansion {
            name,
            rest: &after[end + 1..],
            is_list: is_all || operation.starts_with(b"["),
            is_guarded: operation.starts_with(b":?"),
        });
    }
    let length = match text.first()? {
        b'@' | b'*' | b'0'..=b'9' => 1,
        _ => name_length(text),
    };
    (length > 0).then(|| Expansion {
        name: &text[..length],
        rest: &text[length..],
        is_list: matches!(text[0], b'@' | b'*'),
        is_guarded: false,
    })
}

/// Returns the name of the command in a `$(...)` without quotes that a word starts with.
fn command_inside(word: &[u8]) -> Option<&[u8]> {
    let inner = word.strip_prefix(b"$(")?;
    if inner.starts_with(b"(") {
        return None;
    }
    let ends = |byte: &u8| byte.is_ascii_whitespace() || *byte == b')';
    inner.trim_ascii_start().split(ends).next()
}

fn is_position(name: &[u8]) -> bool {
    name.iter().all(u8::is_ascii_digit) && name != b"0"
}

/// Names of numbers that the shell sets itself.
fn is_number(name: &[u8]) -> bool {
    matches!(
        name,
        b"UID" | b"EUID" | b"PPID" | b"LINENO" | b"RANDOM" | b"SECONDS"
    )
}

fn sounds_like_a_list(name: &[u8]) -> bool {
    let name = name.to_ascii_lowercase();
    let has = |part: &[u8]| memchr::memmem::find(&name, part).is_some();
    name.ends_with(b"s") || has(b"opt") || has(b"flag") || has(b"arg") || has(b"list")
}
