use std::ops::Range;

use memchr::memmem;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{
    Language, Scan,
    pieces::Piece,
    value::{Built, MOST_RESOLVED},
};

const PYTHON: &str = "This builds a shell command from a value, so the value can run any command. Pass a list and drop `shell=True`: `subprocess.run([\"git\", \"clone\", url])`.";
const NODE: &str = "This builds a shell command from a value, so the value can run any command. Use `execFile(\"git\", [\"clone\", url])`, which starts no shell.";
const RUST: &str = "This builds a shell command from a value, so the value can run any command. Start the program itself: `Command::new(\"git\").arg(\"clone\").arg(url)`.";
const C: &str = "This builds a shell command from a value, so the value can run any command. Use `posix_spawn` or `execvp` with a list of arguments.";
const SHELLS: &[&[u8]] = &[
    b"sh",
    b"bash",
    b"zsh",
    b"/bin/sh",
    b"/bin/bash",
    b"/bin/zsh",
    b"cmd",
    b"cmd.exe",
];
const FARTHEST_WRITE: usize = 512;

impl Scan<'_> {
    pub(super) fn check_shell(&mut self, index: usize, code: Code) {
        let command = match self.language {
            Language::Python => self.python_command(index, code),
            Language::TypeScript => self.node_command(index, code),
            Language::Rust => self.rust_command(index, code),
            Language::C => return self.check_c_command(index, code),
        };
        let Some(command) = command else {
            return;
        };
        let at = command.start;
        if self.language == Language::Python {
            if !self.is_fixed_command(&command) {
                self.report(Rule::ShellInjection, at, PYTHON);
            }
            return;
        }
        let is_built = self
            .built_text(command)
            .is_some_and(|text| self.runs_open_value(&text));
        if is_built {
            let message = match self.language {
                Language::TypeScript => NODE,
                _ => RUST,
            };
            self.report(Rule::ShellInjection, at, message);
        }
    }

    /// Whether a command holds a value that could be anything. A helper that is given a whole
    /// command and adds to it runs what its caller chose.
    fn runs_open_value(&self, command: &Built) -> bool {
        let values: Vec<_> = command
            .pieces
            .iter()
            .take(MOST_RESOLVED)
            .filter_map(|piece| match piece {
                Piece::Value(value) => Some(value),
                Piece::Text(_) => None,
            })
            .collect();
        let is_helper = values.iter().any(|value| {
            let is_joined = self.source[..value.start].ends_with(b"join(");
            !is_joined && is_command(self.source[(*value).clone()].trim_ascii())
        });
        !is_helper && self.splices_open_value(command)
    }

    /// Whether all of a command is written in the code of the file, or made safe there.
    fn is_fixed_command(&self, command: &Range<usize>) -> bool {
        if !self.code(command.start).is(b'[') {
            return self.is_fixed_text(command);
        }
        let items = self.arguments(command.start);
        items.iter().all(|item| self.is_fixed_text(&item.value))
    }

    fn is_fixed_text(&self, text: &Range<usize>) -> bool {
        !self.is_open(&self.bytes(text), text.start)
            || self
                .built_text(text.clone())
                .is_some_and(|built| !self.splices_open_value(&built))
    }

    fn splices_open_value(&self, command: &Built) -> bool {
        let values = command.pieces.iter().take(MOST_RESOLVED);
        values.into_iter().any(|piece| {
            let Piece::Value(value) = piece else {
                return false;
            };
            let text = self.source[value.clone()].trim_ascii();
            let assigned = self
                .assigned(command.origin, text)
                .map_or(&b""[..], |tokens| &self.source[self.bytes(&tokens)]);
            self.is_open(value, command.origin) && !is_chosen(text) && !is_chosen(assigned)
        })
    }

    fn python_command(&self, index: usize, code: Code) -> Option<Range<usize>> {
        if self.previous(index) == word::DEF {
            return None;
        }
        match code {
            word::SYSTEM | word::POPEN if self.is_in(index, &[b"os"]) => {
                self.first_argument(index + 1)
            }
            word::GETOUTPUT | word::GETSTATUSOUTPUT => self.first_argument(index + 1),
            word::CREATE_SUBPROCESS_SHELL => self.first_argument(index + 1),
            word::SHELL
                if self.is_set(index, word::TRUE)
                    || (self.is_set(index, Code::NUMBER) && self.text(index + 2) == b"1") =>
            {
                self.first_argument(self.enclosing(index)?)
            }
            word::RUN | word::CALL | word::CHECK_CALL | word::CHECK_OUTPUT | word::POPEN_CLASS => {
                self.explicit_shell(index + 1)
            }
            _ => None,
        }
    }

    fn node_command(&self, index: usize, code: Code) -> Option<Range<usize>> {
        let is_member = self.previous(index).is(b'.');
        match code {
            word::EXEC | word::EXEC_SYNC | word::EXEC_ASYNC => {
                let is_child_process =
                    !is_member || self.is_in(index, &[b"child_process", b"childProcess", b"cp"]);
                let is_imported = memmem::find(self.source, b"child_process").is_some();
                (is_child_process && is_imported)
                    .then(|| self.first_argument(index + 1))
                    .flatten()
            }
            word::SHELL
                if self.code(index + 1).is(b':') && self.code(index + 2) == word::LOWER_TRUE =>
            {
                let options = self.enclosing(index)?;
                self.first_argument(self.enclosing(options)?)
            }
            word::SPAWN | word::SPAWN_SYNC | word::EXEC_FILE | word::EXEC_FILE_SYNC => {
                let arguments = self.arguments(index + 1);
                let [program, list, ..] = arguments.as_slice() else {
                    return None;
                };
                let list = self.arguments(list.value.start);
                self.starts_shell(&program.value)
                    .then(|| self.after_flag(list.into_iter().map(|item| item.value)))
                    .flatten()
            }
            _ => None,
        }
    }

    fn rust_command(&self, index: usize, code: Code) -> Option<Range<usize>> {
        let is_new = code == word::COMMAND
            && self.code(index + 1).is(b':')
            && self.code(index + 3) == word::NEW;
        if !is_new || !self.starts_shell(&self.first_argument(index + 4)?) {
            return None;
        }
        let mut arguments = Vec::new();
        let mut open = index + 4;
        while arguments.len() < 4 {
            let method = self.close_of(open)? + 2;
            open = method + 1;
            match self.text(method) {
                b"arg" => arguments.push(self.first_argument(open)?),
                b"args" => {
                    let mut list = self.first_argument(open)?.start;
                    list += usize::from(self.code(list).is(b'&'));
                    let items = self.arguments(list);
                    arguments.extend(items.into_iter().map(|item| item.value));
                }
                _ => break,
            }
        }
        self.after_flag(arguments.into_iter())
    }

    /// The command in a list such as `["bash", "-c", command]`.
    fn explicit_shell(&self, open: usize) -> Option<Range<usize>> {
        if !self.code(open).is(b'(') || !self.code(open + 1).is(b'[') {
            return None;
        }
        let mut items = self.arguments(open + 1).into_iter().map(|item| item.value);
        let program = items.next()?;
        self.starts_shell(&program)
            .then(|| self.after_flag(items))
            .flatten()
    }

    fn after_flag(
        &self,
        mut arguments: impl Iterator<Item = Range<usize>>,
    ) -> Option<Range<usize>> {
        arguments.find(|argument| {
            argument.len() == 1
                && self.literal(argument.start).is_some_and(|text| {
                    text.eq_ignore_ascii_case(b"/c")
                        || (text.starts_with(b"-") && text.ends_with(b"c"))
                })
        })?;
        arguments.next()
    }

    fn starts_shell(&self, program: &Range<usize>) -> bool {
        program.len() == 1
            && self
                .literal(program.start)
                .is_some_and(|text| SHELLS.contains(&text))
    }

    /// Finds `system(buffer)` after `snprintf(buffer, ...)` put a string into the buffer.
    fn check_c_command(&mut self, index: usize, code: Code) {
        if !matches!(code, word::SYSTEM | word::POPEN) || self.previous(index).is(b'.') {
            return;
        }
        let Some(command) = self.first_argument(index + 1) else {
            return;
        };
        if command.len() != 1 || !self.code(command.start).is_word() {
            return;
        }
        let buffer = self.text(command.start);
        let write = (index.saturating_sub(FARTHEST_WRITE)..index)
            .rev()
            .take_while(|&at| !(self.code(at).is(b'}') && self.tokens[at].indent(self.source) == 0))
            .find(|&at| self.text(at) == buffer && self.previous(at).is(b'('));
        let Some(write) = write else {
            return;
        };
        let is_print = write > 1 && matches!(self.code(write - 2), word::SPRINTF | word::SNPRINTF);
        let splices_text = is_print
            && self.arguments(write - 1).iter().any(|argument| {
                self.literal(argument.value.start)
                    .is_some_and(|format| memmem::find(format, b"%s").is_some())
            });
        if splices_text {
            self.report(Rule::ShellInjection, command.start, C);
        }
    }
}

/// Whether a value is a whole command by its name, which a helper is meant to run.
fn is_command(name: &[u8]) -> bool {
    let name = name.to_ascii_lowercase();
    [&b"cmd"[..], b"command", b"commandstring"]
        .iter()
        .any(|end| name.ends_with(end))
}

/// Whether the code picks or cleans the value itself: a choice, a call without arguments, or a
/// replacement that may escape quotes.
fn is_chosen(value: &[u8]) -> bool {
    value.ends_with(b"()")
        || [&b"?"[..], b" if ", b".replace("]
            .iter()
            .any(|part| memmem::find(value, part).is_some())
}
