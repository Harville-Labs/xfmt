//! Security rules that only concern C, C++ and Rust.

use std::ops::Range;

use memchr::memmem;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Scan, names_credential, shell::is_command};

const SHELL: &str = "This builds a shell command from a value, so the value can run any command. Use `posix_spawn` or `execvp` with a list of arguments.";
const RANDOM_C: &str = "This generator is predictable, so an attacker can guess this secret. Use `getrandom`, `arc4random_buf` or `RAND_bytes`.";
const RANDOM_RUST: &str = "This generator is predictable, so an attacker can guess this secret. Use `getrandom::fill` or `rand::rng()`.";
const FARTHEST_WRITE: usize = 512;
const FARTHEST_FUNCTION: usize = 1024;
const LONGEST_STATEMENT: usize = 48;

impl Scan<'_> {
    pub(super) fn check_native_random(&mut self, index: usize, code: Code) {
        let message = match (self.language, code) {
            (Language::C, word::RAND | word::RANDOM) if self.is_called(index) => RANDOM_C,
            (Language::C, word::MERSENNE | word::MERSENNE_64) => RANDOM_C,
            (Language::Rust, word::FASTRAND | word::SMALL_RNG) if self.code(index + 1).is(b':') => {
                RANDOM_RUST
            }
            _ => return,
        };
        if self.is_for_credential(index) {
            self.report(Rule::WeakRandom, index, message);
        }
    }

    /// Whether the token is the function in a call, and not in its declaration.
    pub(super) fn is_called(&self, index: usize) -> bool {
        let previous = self.previous(index);
        let is_declared = previous.is(b'*') || (previous.is_word() && previous != word::RETURN);
        let is_member = previous.is(b'.') || previous == Code::ARROW;
        self.code(index + 1).is(b'(') && !is_declared && !is_member
    }

    /// Whether the statement fills a credential, or the function makes one by its name.
    pub(super) fn is_for_credential(&self, index: usize) -> bool {
        self.fills_credential(index)
            || self
                .native_function_around(index)
                .is_some_and(|name| names_credential(self.text(name)))
    }

    fn fills_credential(&self, index: usize) -> bool {
        for at in (index.saturating_sub(LONGEST_STATEMENT)..index).rev() {
            let code = self.code(at);
            if code.is_any(b";{}") {
                return false;
            }
            let adds = code.is(b'(')
                && self.previous(at - usize::from(at > 0)).is(b'.')
                && matches!(
                    self.text(at - 1),
                    b"push" | b"push_back" | b"append" | b"push_str"
                );
            if code.is(b'=') || code == Code::UPDATE {
                return self.names_target(at);
            }
            if adds && at > 2 {
                return names_credential(self.text(at - 3));
            }
        }
        false
    }

    /// Whether what is set before this `=` is a credential, as in `token[i] =`.
    fn names_target(&self, equals: usize) -> bool {
        let mut depth = 0usize;
        let first = equals.saturating_sub(LONGEST_STATEMENT);
        for at in (first..equals).rev() {
            let code = self.code(at);
            if code.closes() {
                depth += 1;
            } else if code.opens() {
                let Some(outer) = depth.checked_sub(1) else {
                    return false;
                };
                depth = outer;
            } else if depth == 0 && code.is_word() {
                if self.previous(at).is(b':') {
                    continue;
                }
                return names_credential(self.text(at));
            }
        }
        false
    }

    /// The name of the function around a token.
    fn native_function_around(&self, index: usize) -> Option<usize> {
        let mut closers = Vec::new();
        for at in (index.saturating_sub(FARTHEST_FUNCTION)..index).rev() {
            let code = self.code(at);
            if code.closes() {
                closers.push(at);
                continue;
            }
            if !code.opens() {
                if closers.is_empty() && self.previous(at) == word::FN {
                    return Some(at);
                }
                continue;
            }
            let Some(close) = closers.pop() else {
                continue;
            };
            let name = self.previous(at);
            let is_branch = matches!(
                name,
                word::IF | word::FOR | word::WHILE | word::SWITCH | word::CATCH
            );
            let has_body = closers.is_empty() && code.is(b'(') && self.code(close + 1).is(b'{');
            if self.language == Language::C && has_body && name.is_word() && !is_branch {
                return Some(at - 1);
            }
        }
        None
    }

    pub(super) fn check_c_command(&mut self, index: usize, code: Code) {
        if !matches!(code, word::SYSTEM | word::POPEN) || self.previous(index).is(b'.') {
            return;
        }
        let Some(command) = self.first_argument(index + 1) else {
            return;
        };
        let value = self.without_conversion(command.clone());
        let is_built = if value.len() == 1 && self.code(value.start).is_word() {
            !is_command_parameter(self.text(value.start), self.is_written(value.start, index))
                && self.is_built_above(value.start, index)
        } else {
            self.joins_value(value)
        };
        if is_built {
            self.report(Rule::ShellInjection, command.start, SHELL);
        }
    }

    /// Drops the `.c_str()` after a text.
    fn without_conversion(&self, value: Range<usize>) -> Range<usize> {
        let method = value.end.saturating_sub(3);
        let is_converted = value.len() > 4
            && matches!(self.text(method), b"c_str" | b"data")
            && self.previous(method).is(b'.');
        if is_converted {
            value.start..method - 1
        } else {
            value
        }
    }

    /// Whether an expression puts a value into a text, as in `"rm " + path` or
    /// `std::format("rm {}", path)`.
    fn joins_value(&self, value: Range<usize>) -> bool {
        let Some(open) = value.clone().find(|&at| self.code(at).is(b'(')) else {
            return self.adds_value(value);
        };
        if open > value.start && self.text(open - 1) == b"format" {
            let mut arguments = self
                .arguments(open)
                .into_iter()
                .map(|argument| argument.value);
            let is_text = arguments
                .next()
                .is_some_and(|format| self.code(format.start).is_string());
            return is_text && arguments.any(|argument| self.is_loose(argument));
        }
        let is_wrapped = open == value.start && self.close_of(open) == Some(value.end - 1);
        if is_wrapped {
            return self.adds_value(open + 1..value.end - 1);
        }
        self.adds_value(value)
    }

    fn adds_value(&self, value: Range<usize>) -> bool {
        let mut parts = Vec::new();
        let mut depth = 0usize;
        let mut start = value.start;
        for at in value.clone() {
            let code = self.code(at);
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth = depth.saturating_sub(1);
            } else if code.is(b'+') && depth == 0 {
                parts.push(start..at);
                start = at + 1;
            }
        }
        parts.push(start..value.end);
        let is_text = |part: &Range<usize>| part.clone().any(|at| self.code(at).is_string());
        parts.len() > 1
            && parts.iter().any(is_text)
            && parts.iter().any(|part| self.is_loose(part.clone()))
    }

    /// Whether a part of a text could be anything, and not a text, a number or a constant.
    fn is_loose(&self, part: Range<usize>) -> bool {
        let is_text = part.clone().any(|at| self.code(at).is_string());
        let text = &self.source[self.bytes(&part)];
        let is_safe = [&b"to_string("[..], b"quote", b"Quote", b"escape", b"Escape"]
            .iter()
            .any(|name| memmem::find(text, name).is_some());
        let is_constant =
            |name: &[u8]| name.starts_with(b"k") && name.get(1).is_some_and(u8::is_ascii_uppercase);
        !is_text
            && !is_safe
            && !(part.len() == 1 && is_constant(text))
            && self.is_open(&self.bytes(&part), part.start)
    }

    /// Where a name is set or written to above a token, nearest first.
    fn writes<'a>(&'a self, name: &'a [u8], before: usize) -> impl Iterator<Item = usize> + 'a {
        (before.saturating_sub(FARTHEST_WRITE)..before)
            .rev()
            .take_while(|&at| !(self.code(at).is(b'}') && self.tokens[at].indent(self.source) == 0))
            .filter(move |&at| {
                let next = self.code(at + 1);
                let is_buffer = self.previous(at).is(b'(') && next.is(b',');
                self.text(at) == name && (is_buffer || next.is(b'=') || next == Code::UPDATE)
            })
    }

    fn is_written(&self, name: usize, before: usize) -> bool {
        self.writes(self.text(name), before).next().is_some()
    }

    /// Whether a value went into the text that this name holds.
    fn is_built_above(&self, name: usize, before: usize) -> bool {
        self.writes(self.text(name), before).any(|write| {
            let next = self.code(write + 1);
            if next.is(b',') {
                return self.writes_value(write);
            }
            let start = write + 2;
            let end = (start..start + LONGEST_STATEMENT)
                .find(|&at| self.code(at).is(b';') || self.code(at) == Code::NONE)
                .unwrap_or(start);
            let value = self.without_conversion(start..end);
            self.joins_value(value.clone())
                || (next == Code::UPDATE && !value.is_empty() && self.is_loose(value))
        })
    }

    /// Whether a call such as `sprintf(buffer, "rm %s", path)` or `strcat(buffer, path)` puts a
    /// value into its buffer.
    fn writes_value(&self, buffer: usize) -> bool {
        let arguments = self.arguments(buffer - 1);
        match self.text(buffer.saturating_sub(2)) {
            b"sprintf" | b"snprintf" => arguments.iter().any(|argument| {
                self.literal(argument.value.start)
                    .is_some_and(|format| memmem::find(format, b"%s").is_some())
            }),
            b"strcat" | b"strncat" => arguments
                .get(1)
                .is_some_and(|argument| self.is_loose(argument.value.clone())),
            _ => false,
        }
    }
}

/// Whether a name is that of a whole command that the caller chose.
fn is_command_parameter(name: &[u8], is_written: bool) -> bool {
    !is_written && is_command(name)
}
