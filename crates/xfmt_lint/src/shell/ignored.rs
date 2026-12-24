use memchr::memmem;

use crate::Rule;

use super::{
    Code, Command, Form, Link, Place, downloads,
    tools::{matters, without_wrappers},
};

const DROPPED: &str = "This hides that the command failed, so the script goes on as if it worked. Fix what fails, and delete the part after `||`.";
const UNSET: &str = "After `set +e` nothing notices that the commands below fail. Delete it, or keep the status of the one that may fail: `command || status=$?`.";
const HOOKS: &str =
    "This skips the hooks that check the code. Fix what they report, and delete the option.";
const PEERS: &str = "This installs versions that don't fit together. Update the packages that conflict, or set `overrides` in `package.json`, and delete the option.";
const SYSTEM: &str = "This changes the packages that the system relies on. Install into a virtual environment, for example with `uv sync`.";
const ZERO: &str = "With this option the command succeeds whatever it finds. Fix what it reports, and delete the option.";
const NO_TESTS: &str =
    "With this option the run succeeds without a single test. Write a test, or delete the command.";

/// Ways to run only the tests of the files that changed, which can be none.
const SOME_TESTS: &[&[u8]] = &[
    b"--changed",
    b"--changedSince",
    b"--findRelatedTests",
    b"--onlyChanged",
    b"--watch",
    b"-o",
    b"related",
    b"watch",
];

/// How many commands to look through for the end of a line.
const LONGEST_LINE: usize = 256;

/// Something in a script that hides a failure, or that runs what nobody has checked.
pub(crate) struct Ignored {
    pub(crate) rule: Rule,
    pub(crate) offset: usize,
    pub(crate) message: &'static str,
}

/// What a script does about failures.
#[derive(Default)]
pub(crate) struct Failures {
    pub(crate) ignored: Vec<Ignored>,
    /// Whether it tests, lints, builds or installs something.
    pub(crate) has_check: bool,
}

pub(super) fn read(code: &Code, in_image: bool) -> Failures {
    let mut failures = Failures::default();
    let last_status = [&b"$?"[..], b"PIPESTATUS", b"${?"]
        .iter()
        .filter_map(|status| memmem::rfind(code.source, status))
        .max();
    let mut found = Vec::new();
    let mut report = |offset, message| {
        found.push(Ignored {
            rule: Rule::IgnoredFailure,
            offset,
            message,
        });
    };
    let mut downloads = Vec::new();
    for (index, command) in code.commands.iter().enumerate() {
        let words = words(code, command);
        if words.is_empty() {
            continue;
        }
        downloads.extend(downloads::find(code, index, &words));
        for (word, message) in bad_options(&words, in_image) {
            report(offset(code, word), message);
        }
        if words[..] == [&b"set"[..], b"+e"] && hides_check(code, index, last_status) {
            report(command.start, UNSET);
        }
        if !matters(&words) {
            continue;
        }
        failures.has_check = true;
        if let Some(end) = dropped_by(code, index) {
            report(end, DROPPED);
        }
    }
    found.extend(downloads.into_iter().map(|offset| Ignored {
        rule: Rule::UnverifiedDownload,
        offset,
        message: downloads::MESSAGE,
    }));
    failures.ignored = found;
    failures.ignored.sort_by_key(|found| found.offset);
    failures.ignored.dedup_by_key(|found| found.offset);
    failures
}

fn words<'a>(code: &Code<'a>, command: &Command) -> Vec<&'a [u8]> {
    if command.form != Form::Simple {
        return Vec::new();
    }
    let arguments = code.arguments(command).into_iter();
    arguments.map(|word| code.text(word)).collect()
}

fn offset(code: &Code, word: &[u8]) -> usize {
    word.as_ptr() as usize - code.source.as_ptr() as usize
}

/// Finds the `true` in `command || true`, also at the end of a longer line.
fn dropped_by(code: &Code, index: usize) -> Option<usize> {
    let command = &code.commands[index];
    if matches!(command.place, Place::If | Place::Loop | Place::Repeated)
        || command.after == Link::None
    {
        return None;
    }
    let rest = code.commands[index + 1..].iter().take(LONGEST_LINE);
    let end = rest
        .take_while(|next| next.block != command.block || next.statement == command.statement)
        .filter(|next| next.block == command.block)
        .find(|next| next.before == Link::Or)?;
    let does_nothing = matches!(
        words(code, end)[..],
        [b"true" | b":" | b"/bin/true"] | [b"exit" | b"return", b"0"]
    );
    (does_nothing && !hands_on_output(code, index)).then_some(end.start)
}

/// Whether something else reads what the command says, so that the script may look there.
fn hands_on_output(code: &Code, index: usize) -> bool {
    let command = &code.commands[index];
    let mut targets = code.words[command.words.clone()]
        .iter()
        .filter(|word| word.is_target)
        .map(|word| code.text(word));
    let is_file = |target: &[u8]| {
        target != b"/dev/null"
            && !target
                .iter()
                .all(|byte| byte.is_ascii_digit() || *byte == b'-')
    };
    let next = code.commands[index + 1..]
        .iter()
        .take(LONGEST_LINE)
        .find(|next| next.block == command.block);
    let is_shortened =
        next.is_some_and(|next| matches!(code.name(next), b"tail" | b"head" | b"cat"));
    targets.any(is_file) || (command.after == Link::Pipe && !is_shortened)
}

/// Whether a check fails silently below `set +e`, because more commands follow and nothing reads
/// its status.
fn hides_check(code: &Code, index: usize, last_status: Option<usize>) -> bool {
    let after = &code.commands[index + 1..];
    let end = after
        .iter()
        .find(
            |next| matches!(words(code, next)[..], [b"set", option, ..] if option.contains(&b'e')),
        )
        .map_or(code.source.len(), |next| next.start);
    let within = after.iter().take_while(|next| next.start < end);
    last_status < Some(code.commands[index].start)
        && within.enumerate().any(|(at, next)| {
            let is_free = next.after == Link::None && next.block == code.commands[index].block;
            is_free && at + 1 < after.len() && matters(&words(code, next))
        })
}

fn bad_options<'a>(words: &[&'a [u8]], in_image: bool) -> Vec<(&'a [u8], &'static str)> {
    let words = without_wrappers(words);
    let Some((&name, rest)) = words.split_first() else {
        return Vec::new();
    };
    let has = |verbs: &[&[u8]]| rest.iter().any(|word| verbs.contains(word));
    let judge = |word: &[u8]| match (name, word) {
        (b"git", b"--no-verify") if has(&[b"commit", b"push", b"merge"]) => Some(HOOKS),
        (b"npm", b"--force" | b"-f" | b"--legacy-peer-deps")
            if has(&[b"install", b"i", b"ci"]) && !has(&[b"-g", b"--global"]) =>
        {
            Some(PEERS)
        }
        (_, b"--break-system-packages") if !in_image && has(&[b"install"]) => Some(SYSTEM),
        (b"ruff" | b"flake8" | b"pylint", b"--exit-zero")
        | (b"golangci-lint", b"--issues-exit-code=0") => Some(ZERO),
        (_, b"--passWithNoTests" | b"--pass-with-no-tests") if !has(SOME_TESTS) => Some(NO_TESTS),
        _ => None,
    };
    let found = rest.iter().filter_map(|&word| Some((word, judge(word)?)));
    found.collect()
}
