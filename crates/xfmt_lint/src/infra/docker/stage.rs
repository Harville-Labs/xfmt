use super::Line;
use crate::{Finding, Rule, spelling::distance};

const REPLACED: &str =
    "Another one further down in this stage replaces it, so it never runs. Delete one of them.";
const REPEATED: &str = "Another stage above has this name, so nothing can refer to that one any more. Rename one of them.";
const LIST: &str = "This isn't a list in JSON, so the build runs it as shell text, brackets included. Use double quotes around each part, with commas between them and none at the end.";
const SHELL: &str = "A shell runs this line, so `CMD` and the arguments of `docker run` are dropped, and signals may never reach the program. Write it as a list: `ENTRYPOINT [\"program\", \"argument\"]`.";
const LONGEST_NAME: usize = 64;

/// The stages of a Dockerfile, up to the line that is being checked.
#[derive(Default)]
pub(super) struct Stages {
    /// The name of every stage of the file, in lowercase.
    names: Vec<Option<Vec<u8>>>,
    /// How many stages have started.
    pub(super) count: usize,
    /// The last `CMD` and `ENTRYPOINT` of the current stage.
    starts: [Option<usize>; 2],
}

impl Stages {
    pub(super) fn of(lines: &[Line]) -> Self {
        let first_lines = lines.iter().filter(|line| line.keyword() == b"FROM");
        Self {
            names: first_lines
                .map(|line| line.arguments().nth(2).map(<[u8]>::to_ascii_lowercase))
                .collect(),
            ..Self::default()
        }
    }

    /// The stages that ended above the current one.
    fn above(&self) -> &[Option<Vec<u8>>] {
        &self.names[..self.count.saturating_sub(1)]
    }

    /// Notes a line that starts a stage.
    pub(super) fn enter(&mut self, line: &Line, findings: &mut Vec<Finding>) {
        if line.keyword() != b"FROM" {
            return;
        }
        self.count += 1;
        self.starts = [None; 2];
        if let Some(name) = line.arguments().nth(2)
            && self.contain(name)
        {
            findings.push(line.report(Rule::Redefinition, name, REPEATED));
        }
    }

    /// Finds a stage above by its name.
    pub(super) fn find(&self, name: &[u8]) -> Option<usize> {
        self.above().iter().rposition(|stage| {
            stage
                .as_ref()
                .is_some_and(|stage| stage.eq_ignore_ascii_case(name))
        })
    }

    pub(super) fn contain(&self, name: &[u8]) -> bool {
        self.find(name).is_some() || number(name).is_some_and(|number| number < self.above().len())
    }

    pub(super) fn have_one_that_starts_with(&self, start: &[u8]) -> bool {
        let mut names = self.above().iter().flatten();
        !start.is_empty()
            && names.any(|name| {
                name.len() > start.len() && name[..start.len()].eq_ignore_ascii_case(start)
            })
    }

    /// Says why a name can only have been meant as a stage, if it can.
    pub(super) fn explain_missing(&self, name: &[u8]) -> Option<String> {
        let shown = String::from_utf8_lossy(name);
        if number(name).is_some() {
            let count = self.above().len();
            return Some(format!(
                "Stage {shown} doesn't exist here: {count} come before this one, and they count from 0. Give the stage a name, and use that."
            ));
        }
        let name = name.to_ascii_lowercase();
        let below = self.names.get(self.count..).unwrap_or_default();
        if below.iter().flatten().any(|stage| *stage == name) {
            return Some(format!(
                "The stage `{shown}` starts further down. Move it above this one."
            ));
        }
        let is_short = name.len() <= LONGEST_NAME;
        let mut above = self.above().iter().flatten();
        let near = above.find(|stage| {
            is_short
                && stage.len() > 3
                && stage.len() <= LONGEST_NAME
                && distance(stage, &name) == 1
        })?;
        Some(format!(
            "No stage is called `{shown}`, so the build looks for an image with that name. Did you mean `{}`?",
            String::from_utf8_lossy(near)
        ))
    }

    /// Checks what a container starts.
    pub(super) fn check_start(&mut self, line: &Line, findings: &mut Vec<Finding>) {
        let is_entrypoint = line.keyword() == b"ENTRYPOINT";
        let command = line.after_flags().trim_ascii();
        let last = &mut self.starts[usize::from(is_entrypoint)];
        if let Some(replaced) = last.replace(line.instruction.start) {
            findings.push(Finding::new(Rule::Redefinition, replaced, REPLACED));
        }
        let is_list = line.is_list();
        if !is_list && command.starts_with(b"[") && command.ends_with(b"]") && !is_test(command) {
            findings.push(line.report(Rule::InvalidValue, command, LIST));
        } else if is_entrypoint && !is_list && !command.is_empty() && !needs_shell(command) {
            findings.push(line.report(Rule::ShellEntrypoint, command, SHELL));
        }
    }
}

/// Whether a command in brackets is the test `[ -f a ]` or `[[ -f a ]]`.
fn is_test(command: &[u8]) -> bool {
    command.starts_with(b"[ -") || command.starts_with(b"[[") || command.starts_with(b"[ !")
}

/// Whether a command does something that only a shell can.
fn needs_shell(command: &[u8]) -> bool {
    let is_special = |byte: &u8| b"$&|;<>()*`~".contains(byte);
    command.iter().any(is_special) || command.starts_with(b"exec ")
}

fn number(name: &[u8]) -> Option<usize> {
    std::str::from_utf8(name).ok()?.parse().ok()
}
