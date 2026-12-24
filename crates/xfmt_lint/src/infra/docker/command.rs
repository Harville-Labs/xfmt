use memchr::memmem;

use super::Line;
use crate::{
    Finding, Rule,
    shell::{Shell, Step},
};

const ASKS: &str = "This asks whether to go on, and nobody can answer during a build. Add `-y`.";
const STALE: &str = "The build keeps the result of this line, so a later `install` can use an old package list and fail. Put both in one `RUN`: `apt-get update && apt-get install -y ...`.";
const LOST: &str = "Each `RUN` starts a new shell, so this has no effect on the next line. Use `WORKDIR` for a folder and `ENV` for a variable, or join it with the command that needs it.";
/// Commands that only change the shell that they run in.
const FORGOTTEN: &[&[u8]] = &[
    b"alias", b"cd", b"export", b"set", b"shopt", b"umask", b"unset",
];
const INSTALLS: &[&[u8]] = &[b"install", b"upgrade", b"dist-upgrade", b"build-dep"];

/// Checks what the `RUN` lines of a stage do.
pub(super) struct Commands {
    /// Whether a setting answers every question of `apt-get`.
    is_answered: bool,
    /// Where a line only downloads the package list.
    update: Option<usize>,
}

impl Commands {
    pub(super) fn new(source: &[u8]) -> Self {
        Self {
            is_answered: memmem::find(source, b"Assume-Yes").is_some()
                || memmem::find(source, b"assumeyes").is_some(),
            update: None,
        }
    }

    pub(super) fn enter_stage(&mut self) {
        self.update = None;
    }

    pub(super) fn check(&mut self, line: &Line, shell: &mut Shell, findings: &mut Vec<Finding>) {
        let has_cache = line
            .flags()
            .any(|flag| flag.starts_with(b"--mount=type=cache"));
        let Some((script, body)) = line.script() else {
            return;
        };
        let Some(commands) = shell.split(script) else {
            return;
        };
        let locate = |part: &[u8]| {
            let start = part.as_ptr() as usize - script.as_ptr() as usize;
            body.map_or_else(|| line.locate(part), |body| body + start)
        };
        let ignored = shell.failures(script, true).ignored;
        findings.extend(ignored.iter().map(|found| {
            let at = locate(&script[found.offset..]);
            Finding::new(Rule::IgnoredFailure, at, found.message)
        }));
        let is_forgotten = |step: &Step| {
            step.is_simple
                && step
                    .words
                    .first()
                    .is_none_or(|name| FORGOTTEN.contains(name))
        };
        if let Some(first) = commands.first()
            && commands.iter().all(is_forgotten)
        {
            let part = first.words.first().copied().unwrap_or(script);
            findings.push(Finding::new(Rule::UselessExpression, locate(part), LOST));
        }
        let is_answered =
            self.is_answered || commands.iter().any(|step| step.words[..] == [b"yes"]);
        let mut has_update = false;
        let mut has_install = false;
        for Step { words, .. } in &commands {
            let Some(install) = Install::read(words) else {
                has_update |= is_update(words);
                continue;
            };
            has_install = true;
            if install.asks && !is_answered {
                let at = locate(install.word);
                findings.push(Finding::new(Rule::InteractiveInstall, at, ASKS));
            }
            if !has_update
                && install.is_apt
                && let Some(update) = self.update.take()
            {
                findings.push(Finding::new(Rule::StalePackageList, update, STALE));
            }
        }
        if has_update && !has_install && !has_cache {
            self.update = Some(line.instruction.start);
        } else if has_update {
            self.update = None;
        }
    }
}

struct Install<'a> {
    word: &'a [u8],
    is_apt: bool,
    /// Whether nothing answers its questions.
    asks: bool,
}

impl<'a> Install<'a> {
    fn read(words: &[&'a [u8]]) -> Option<Self> {
        let words = without_wrappers(words);
        let (name, rest) = words.split_first()?;
        let is_apt = matches!(*name, b"apt-get" | b"apt");
        if !is_apt && !matches!(*name, b"yum" | b"dnf") {
            return None;
        }
        let word = rest.iter().find(|word| INSTALLS.contains(word))?;
        let answers = |word: &&&[u8]| {
            let is_short = word.starts_with(b"-") && !word.starts_with(b"--");
            let is_variable = word.starts_with(b"$") || word.starts_with(b"\"$");
            let is_long = matches!(
                **word,
                b"--yes"
                    | b"--assume-yes"
                    | b"--assumeyes"
                    | b"--assumeno"
                    | b"--dry-run"
                    | b"--simulate"
                    | b"--download-only"
                    | b"--print-uris"
                    | b"--force-yes"
            );
            is_long
                || is_variable
                || (is_short
                    && (word.contains(&b'y') || is_apt && matches!(**word, b"-qq" | b"-s" | b"-d")))
        };
        Some(Self {
            word,
            is_apt,
            asks: rest.iter().find(answers).is_none(),
        })
    }
}

fn is_update(words: &[&[u8]]) -> bool {
    let words = without_wrappers(words);
    matches!(words.first(), Some(&(b"apt-get" | b"apt"))) && words.contains(&&b"update"[..])
}

fn without_wrappers<'a, 'b>(words: &'b [&'a [u8]]) -> &'b [&'a [u8]] {
    let is_wrapper = |word: &&&[u8]| matches!(**word, b"sudo" | b"exec" | b"time" | b"eatmydata");
    let count = words.iter().take_while(is_wrapper).count();
    &words[count..]
}
