use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const LOST: &str = "This drops the caught error, so nobody learns what went wrong. Pass it on: `new Error(\"...\", { cause: error })`.";
const MOST_BLOCKS: usize = 32;
/// A block with more tokens before the new error is not judged.
const LONGEST_HANDLER: usize = 1024;
const LONGEST_NAME: usize = 32;
const LONGEST_QUESTION: usize = 64;
const LONGEST_READ: usize = 128;
/// What turns a text into a value, and fails when the text is wrong.
const READERS: &[&str] = &[
    "URL",
    "RegExp",
    "BigInt",
    "atob",
    "decodeURI",
    "decodeURIComponent",
];

/// The block that handles an error.
struct Handler {
    /// The `catch` after a `try`.
    keyword: Option<usize>,
    open: usize,
    /// The name of the error, if it has one.
    error: Option<usize>,
}

impl Analysis<'_> {
    /// Checks `throw new Error(...)` in a `catch`, or in a callback of `.catch(...)`.
    pub(super) fn check_script_cause(&mut self, index: usize) {
        if self.code(index + 1) != word::NEW || !self.code(index + 2).is_word() {
            return;
        }
        let Some(handler) = self.handler() else {
            return;
        };
        let lines = handler.open + 1..self.end_of_call(index);
        if lines.len() > LONGEST_HANDLER {
            return;
        }
        let is_kept = handler
            .error
            .is_some_and(|error| self.keeps_error(error, index));
        if !is_kept
            && !self.knows_error(handler.error, lines)
            && !self.only_parses_text(&handler)
            && !self.is_test(index)
        {
            self.report(Rule::LostCause, index, LOST);
        }
    }

    fn end_of_call(&self, throw: usize) -> usize {
        let start = throw + 1;
        let open = (start..start + LONGEST_NAME).find(|&at| self.code(at).is(b'('));
        open.and_then(|open| self.close_of(open)).unwrap_or(start)
    }

    fn handler(&self) -> Option<Handler> {
        for &open in self.open.iter().rev().take(MOST_BLOCKS) {
            let open = open as usize;
            if !self.code(open).is(b'{') {
                continue;
            }
            let before = self.previous(open);
            if before == word::CATCH {
                return Some(Handler {
                    keyword: Some(open - 1),
                    open,
                    error: None,
                });
            }
            if before == Code::ARROW {
                return self.caught_by_callback(open);
            }
            if before.is(b')') {
                let start = self.partner(open - 1)?;
                match self.previous(start) {
                    word::CATCH => {
                        let error = Some(start + 1).filter(|&name| self.code(name).is_word());
                        return Some(Handler {
                            keyword: Some(start - 1),
                            open,
                            error,
                        });
                    }
                    word::IF | word::FOR | word::WHILE | word::SWITCH | word::AWAIT => {}
                    _ => return None,
                }
            } else if before.is_word()
                && !matches!(before, word::ELSE | word::DO | word::TRY | word::FINALLY)
            {
                return None;
            }
        }
        None
    }

    /// Reads `.catch((error) => {`, whose body opens here.
    fn caught_by_callback(&self, open: usize) -> Option<Handler> {
        let last = open.checked_sub(2)?;
        let first = if self.code(last).is(b')') {
            self.partner(last)?
        } else {
            last
        };
        let call = first.checked_sub(1 + usize::from(self.previous(first) == word::ASYNC))?;
        let is_catch = self.code(call).is(b'(')
            && self.previous(call) == word::CATCH
            && self.is_member(call - 1);
        let name = if first == last { first } else { first + 1 };
        is_catch.then(|| Handler {
            keyword: None,
            open,
            error: Some(name).filter(|&name| self.code(name).is_word()),
        })
    }

    /// Whether the new error holds the caught one, as in `{ cause: error }`.
    fn keeps_error(&self, error: usize, throw: usize) -> bool {
        let close = self.end_of_call(throw);
        let mut at = self.partner(close).unwrap_or(close) + 1;
        while at < close {
            let is_call = self.code(at).is(b'(');
            let is_named = matches!(self.text(at), "cause" | "stack");
            if is_named && self.code(at + 1).is_any(b":,)}") {
                return true;
            }
            if self.code(at) == self.code(error)
                && !self.is_member(at)
                && self.code(at + 1).is_any(b"),}]")
            {
                return true;
            }
            at = self.close_of(at).filter(|_| is_call).unwrap_or(at) + 1;
        }
        false
    }

    /// Whether the lines up to the new error ask which error it is, so that they know the answer, or
    /// hand it to something that writes it down.
    fn knows_error(&self, error: Option<usize>, lines: Range<usize>) -> bool {
        let mut names: Vec<Code> = error.map(|error| self.code(error)).into_iter().collect();
        for at in lines {
            let code = self.code(at);
            if code == word::CONST && self.code(at + 2).is(b'=') {
                let value = at + 3..at + 3 + LONGEST_NAME;
                let is_about_error = value
                    .take_while(|&at| !self.code(at).is(b';'))
                    .any(|at| names.contains(&self.code(at)));
                if is_about_error {
                    names.push(self.code(at + 1));
                }
                continue;
            }
            let is_question = matches!(code, word::IF | word::SWITCH);
            if !(is_question || self.writes_down(at)) || !self.code(at + 1).is(b'(') {
                continue;
            }
            let arguments = at + 2..self.close_of(at + 1).unwrap_or(at);
            let mut arguments = arguments.take(LONGEST_QUESTION);
            if arguments.any(|at| {
                names.contains(&self.code(at)) || (is_question && self.text(at) == "aborted")
            }) {
                return true;
            }
        }
        false
    }

    /// Whether this is the name of a call such as `console.error` or `reportError`.
    fn writes_down(&self, index: usize) -> bool {
        if !self.code(index).is_word() || !self.code(index + 1).is(b'(') {
            return false;
        }
        let name = self.text(index);
        let owner = index.checked_sub(2).filter(|_| self.is_member(index));
        let is_log = owner.is_some_and(|owner| {
            let owner = self.text(owner).to_ascii_lowercase();
            owner == "console" || owner.ends_with("log") || owner.ends_with("logger")
        });
        is_log
            || ["report", "capture", "log"]
                .iter()
                .any(|start| name.starts_with(start))
    }

    /// Whether the `try` only reads a text, so that the error says no more than that it is wrong.
    fn only_parses_text(&self, handler: &Handler) -> bool {
        let Some(close) = handler.keyword.and_then(|keyword| keyword.checked_sub(1)) else {
            return false;
        };
        let Some(open) = self.partner(close) else {
            return false;
        };
        let lines = open + 1..close.min(open + LONGEST_READ);
        let reads = |at: usize| {
            let name = self.text(at);
            let is_parse = name == "parse" && at > 1 && self.text(at - 2) == "JSON";
            is_parse || READERS.contains(&name)
        };
        lines.clone().any(reads) && !lines.clone().any(|at| self.code(at) == word::AWAIT)
    }
}
