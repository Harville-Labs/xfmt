use std::collections::HashSet;

use memchr::memchr_iter;

use super::{Line, stage::Stages};
use crate::{Finding, Rule};

/// Arguments that the build sets by itself.
const GIVEN: &[&[u8]] = &[
    b"BUILDARCH",
    b"BUILDOS",
    b"BUILDOSVERSION",
    b"BUILDPLATFORM",
    b"BUILDVARIANT",
    b"TARGETARCH",
    b"TARGETOS",
    b"TARGETOSVERSION",
    b"TARGETPLATFORM",
    b"TARGETSTAGE",
    b"TARGETVARIANT",
];

type Set = HashSet<Vec<u8>>;

/// The arguments and variables that a Dockerfile sets.
#[derive(Default)]
pub(super) struct Names {
    /// The arguments above the first stage, which only `FROM` can read.
    global: Set,
    /// What each stage sets, along with what it takes from the stage that it starts from.
    stages: Vec<Set>,
    /// The image that the current stage starts from.
    image: Vec<u8>,
}

impl Names {
    pub(super) fn check(&mut self, line: &Line, stages: &Stages, findings: &mut Vec<Finding>) {
        let keyword = line.keyword();
        if keyword == b"FROM" {
            self.enter(line, stages, findings);
            return;
        }
        let Some(current) = self.stages.last_mut() else {
            if keyword == b"ARG" {
                self.global.extend(line.words().map(name_before_value));
            }
            return;
        };
        let is_command = matches!(
            keyword,
            b"RUN" | b"CMD" | b"ENTRYPOINT" | b"HEALTHCHECK" | b"ONBUILD" | b"SHELL"
        );
        for (at, name) in read_names(&line.text) {
            let is_lost = self.global.contains(name)
                && !current.contains(name)
                && !comes_with(name, &self.image)
                && !(is_command && is_set_in(&line.text, name));
            let may_be_set_later = matches!(
                keyword,
                b"CMD" | b"ENTRYPOINT" | b"HEALTHCHECK" | b"ONBUILD" | b"SHELL"
            );
            if is_lost && !may_be_set_later {
                current.insert(name.to_vec());
                let shown = String::from_utf8_lossy(name);
                let message = format!(
                    "`{shown}` is empty here. An `ARG` above the first `FROM` only counts for `FROM` lines. Add `ARG {shown}` to this stage."
                );
                findings.push(line.report(Rule::UndefinedName, &line.text[at..], message));
            }
        }
        if keyword == b"ARG" {
            current.extend(line.words().map(name_before_value));
        } else if keyword == b"ENV" {
            let has_pairs = line.words().next().is_some_and(|word| word.contains(&b'='));
            let count = if has_pairs { usize::MAX } else { 1 };
            current.extend(line.words().take(count).map(name_before_value));
        }
    }

    fn enter(&mut self, line: &Line, stages: &Stages, findings: &mut Vec<Finding>) {
        let image = line.arguments().next().unwrap_or_default();
        for (at, name) in read_names(&line.text) {
            if !self.global.contains(name) && !GIVEN.contains(&name) {
                let shown = String::from_utf8_lossy(name);
                let message = format!(
                    "Nothing sets `{shown}` for a `FROM` line. Add `ARG {shown}` above the first `FROM`."
                );
                findings.push(line.report(Rule::UndefinedName, &line.text[at..], message));
            }
        }
        let taken = stages.find(image).and_then(|stage| self.stages.get(stage));
        self.stages.push(taken.cloned().unwrap_or_default());
        self.image = image.to_ascii_lowercase();
    }
}

fn name_before_value(word: &[u8]) -> Vec<u8> {
    let name = word.split(|&byte| byte == b'=').next();
    name.unwrap_or_default().to_vec()
}

/// Whether an image sets a variable itself, as `node` does with `NODE_VERSION`.
fn comes_with(name: &[u8], image: &[u8]) -> bool {
    let product = name.split(|&byte| byte == b'_').next().unwrap_or_default();
    name.ends_with(b"_VERSION")
        && memchr::memmem::find(image, &product.to_ascii_lowercase()).is_some()
}

/// Whether a command sets a variable before it reads it.
fn is_set_in(command: &[u8], name: &[u8]) -> bool {
    memchr::memmem::find_iter(command, name).any(|at| {
        let before = command[..at].last();
        let after = command.get(at + name.len());
        let is_word = before.is_none_or(|&byte| !is_part(byte) && !matches!(byte, b'$' | b'{'));
        let is_read = command[..at].ends_with(b"read ") || command[..at].ends_with(b"for ");
        is_word && (after == Some(&b'=') || is_read)
    })
}

/// Finds `$NAME` and `${NAME}` outside single quotes, and where they start. It leaves out those
/// with a default, as in `${NAME:-a}`.
fn read_names(text: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let mut checked = 0;
    let mut quote = None;
    memchr_iter(b'$', text).filter_map(move |at| {
        while checked < at {
            match (quote, text[checked]) {
                (None, byte @ (b'"' | b'\'')) => quote = Some(byte),
                (Some(open), byte) if open == byte => quote = None,
                (None | Some(b'"'), b'\\') => checked += 1,
                _ => {}
            }
            checked += 1;
        }
        let is_escaped = checked > at;
        let rest = &text[at + 1..];
        let has_brace = rest.first() == Some(&b'{');
        let name = &rest[usize::from(has_brace)..];
        let length = name.iter().take_while(|&&byte| is_part(byte)).count();
        let is_name = length > 0 && !name[0].is_ascii_digit();
        let is_whole = !has_brace || name.get(length) == Some(&b'}');
        (is_name && is_whole && !is_escaped && quote != Some(b'\'')).then(|| (at, &name[..length]))
    })
}

fn is_part(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}
