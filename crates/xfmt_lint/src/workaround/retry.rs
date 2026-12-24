use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Reader};

const ENDLESS: &str = "This tries again at once and forever when the error stays. Limit the attempts, wait between them, and raise the last error.";
/// Parts of names that wait, count or ask a person.
const PATIENCE: &[&str] = &[
    "sleep", "wait", "backoff", "delay", "timeout", "attempt", "retry", "retries", "tries",
    "input", "prompt", "question", "accept", "recv", "read", "queue",
];
/// Errors that say to try again at once, or that come after a wait.
const PASSING: &[&[u8]] = &[
    b"InterruptedError",
    b"BlockingIOError",
    b"FileExistsError",
    b"Empty",
    b"Full",
];
const LOGS: &[&[u8]] = &[
    b"print",
    b"debug",
    b"info",
    b"warning",
    b"warn",
    b"error",
    b"exception",
    b"log",
];

impl Reader<'_> {
    /// Checks for loops that only end when a `try` works.
    pub(super) fn check_retries(&mut self) {
        for index in 0..self.tokens.len() {
            let is_endless = match self.language {
                Language::Python => {
                    self.code(index) == word::WHILE
                        && self.starts_line(index)
                        && self.retries_in_python(index)
                }
                Language::Script => {
                    matches!(self.code(index), word::WHILE | word::FOR)
                        && !self.is_member(index)
                        && self.retries_in_script(index)
                }
            };
            if is_endless {
                self.report(Rule::EndlessRetry, index, ENDLESS);
            }
        }
    }

    fn retries_in_python(&self, start: usize) -> bool {
        let is_open =
            matches!(self.text(start + 1), b"True" | b"1") && self.code(start + 2).is(b':');
        let attempt = start + 3;
        if !is_open || self.code(attempt) != word::TRY {
            return false;
        }
        let end = self.block_end(start);
        let mut handler = self.block_end(attempt);
        if self.is_patient(start..end) || !self.leaves(attempt..handler) || handler >= end {
            return false;
        }
        while handler < end {
            let body_end = self.block_end(handler);
            if self.code(handler) != word::EXCEPT || !self.goes_on(handler, body_end) {
                return false;
            }
            handler = body_end;
        }
        true
    }

    /// Whether a handler does nothing but log and start over.
    fn goes_on(&self, handler: usize, end: usize) -> bool {
        let mut line = handler;
        while line < end && !self.code(line).is(b':') {
            if PASSING.contains(&self.text(line)) {
                return false;
            }
            line = self.close_of(line).unwrap_or(line) + 1;
        }
        line += 1;
        while line < end {
            let next = self.line_end(line);
            if !self.is_idle(line..next) {
                return false;
            }
            line = next;
        }
        true
    }

    /// Whether a statement only logs or goes on with the loop.
    fn is_idle(&self, statement: Range<usize>) -> bool {
        if matches!(self.code(statement.start), word::CONTINUE | word::PASS) {
            return true;
        }
        let mut callee = statement.start;
        while self.code(callee + 1).is(b'.') {
            callee += 2;
        }
        LOGS.contains(&self.text(callee))
            && self
                .close_of(callee + 1)
                .is_some_and(|close| close < statement.end)
    }

    fn retries_in_script(&self, start: usize) -> bool {
        let open = start + 1;
        let is_open = self.reads(open, &["(", "true", ")", "{"])
            || self.reads(open, &["(", ";", ";", ")", "{"]);
        let Some(body) = self
            .close_of(open)
            .filter(|_| is_open)
            .map(|close| close + 1)
        else {
            return false;
        };
        let attempt = body + 1;
        let blocks = || {
            let end = self.close_of(body)?;
            let attempt_end = self.close_of(attempt + 1)?;
            let mut handler = attempt_end + 2;
            if self.code(handler).is(b'(') {
                handler = self.close_of(handler)? + 1;
            }
            Some((end, attempt_end, handler, self.close_of(handler)?))
        };
        if self.code(attempt) != word::TRY {
            return false;
        }
        let Some((end, attempt_end, handler, handler_end)) = blocks() else {
            return false;
        };
        self.code(attempt_end + 1) == word::CATCH
            && handler_end + 1 == end
            && !self.is_patient(start..end)
            && self.leaves(attempt..attempt_end)
            && self.only_logs(handler + 1..handler_end)
    }

    fn only_logs(&self, body: Range<usize>) -> bool {
        let mut at = body.start;
        while at < body.end {
            let end = (at..body.end)
                .find(|&index| self.code(index).is(b';'))
                .unwrap_or(body.end);
            if !self.is_idle(at..end) {
                return false;
            }
            at = end + 1;
        }
        true
    }

    fn leaves(&self, attempt: Range<usize>) -> bool {
        attempt
            .into_iter()
            .any(|index| matches!(self.code(index), word::RETURN | word::BREAK))
    }

    /// Whether the loop waits, counts or asks someone.
    fn is_patient(&self, body: Range<usize>) -> bool {
        body.into_iter().any(|index| {
            let code = self.code(index);
            if code == Code::UPDATE || matches!(code, word::RAISE | word::THROW | word::YIELD) {
                return true;
            }
            let name = self.text(index).to_ascii_lowercase();
            code.is_word()
                && code != word::AWAIT
                && std::str::from_utf8(&name)
                    .is_ok_and(|name| PATIENCE.iter().any(|part| name.contains(part)))
        })
    }
}
