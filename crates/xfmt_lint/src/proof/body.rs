use std::{collections::HashSet, ops::Range};

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Reader};

const EMPTY: &str = "This test does nothing, so it always passes. Write it, or delete it.";
const PRINTS: &str =
    "This test prints its result and checks nothing. Compare the result with the value you expect.";

/// Parts of names that check something, or that may.
const CHECKS: &[&str] = &[
    "assert",
    "expect",
    "raises",
    "warns",
    "fail",
    "verif",
    "check",
    "should",
    "ensure",
    "must",
    "compar",
    "match",
    "snapshot",
    "valid",
    "wait",
    "equal",
    "approx",
    "golden",
    "roundtrip",
    "round_trip",
    "prove",
    "confirm",
    "require",
    "panic",
    "unwrap",
    "same",
    "diff",
    "abort",
    "exit",
    "test",
];

impl Reader<'_> {
    pub(super) fn check_body(&mut self, name: usize, body: Range<usize>) {
        if self.is_empty(&body) {
            self.report(Rule::EmptyTest, name, EMPTY);
        } else if self.ends_in_print(&body) && !self.may_check(body) {
            self.report(Rule::EmptyTest, name, PRINTS);
        }
    }

    fn is_empty(&self, body: &Range<usize>) -> bool {
        self.language != Language::Rust
            && body.clone().all(|index| {
                let code = self.code(index);
                let is_docstring = index == body.start && code == Code::STRING;
                is_docstring || code == word::PASS || code.is(b'.')
            })
    }

    /// Whether the last statement prints a value.
    fn ends_in_print(&self, body: &Range<usize>) -> bool {
        let end = body.end - usize::from(self.previous(body.end).is(b';'));
        if !self.previous(end).is(b')') {
            return false;
        }
        let mut depth = 0usize;
        let mut open = end - 1;
        loop {
            depth += usize::from(self.code(open).closes());
            depth -= usize::from(self.code(open).opens());
            if depth == 0 {
                break;
            }
            if open <= body.start {
                return false;
            }
            open -= 1;
        }
        let print = open.saturating_sub(1);
        let prints = match self.language {
            Language::Python => self.code(print) == word::PRINT && self.starts_line(print),
            Language::Script => {
                self.code(print) == word::LOG && self.code(print.saturating_sub(2)) == word::CONSOLE
            }
            Language::Rust => {
                self.code(print).is(b'!')
                    && matches!(self.text(print - 1), b"println" | b"eprintln" | b"dbg")
            }
            Language::Cpp => false,
        };
        let arguments = open + 1..end - 1;
        let has_value = arguments.clone().any(|index| self.code(index).is_word());
        let goes_elsewhere = arguments.clone().any(|index| self.text(index) == b"file");
        prints && has_value && !goes_elsewhere
    }

    /// Whether anything in a test checks a result, or could leave that to another function.
    fn may_check(&mut self, body: Range<usize>) -> bool {
        let helpers = self.helpers.take().unwrap_or_else(|| self.note_helpers());
        let may_check = body.into_iter().any(|index| {
            let code = self.code(index);
            if !code.is_word() {
                return code.is(b'?') && self.language == Language::Rust;
            }
            matches!(code, word::RAISE | word::THROW | word::YIELD | word::EXCEPT)
                || self.is_check(index)
                || self.calls_helper(index, &helpers)
        });
        self.helpers = Some(helpers);
        may_check
    }

    /// Whether the name of a function says that it checks something.
    pub(super) fn is_check(&self, index: usize) -> bool {
        let text = self.text(index).to_ascii_lowercase();
        let text = std::str::from_utf8(&text).unwrap_or_default();
        text != "await" && CHECKS.iter().any(|part| text.contains(part))
    }

    fn calls_helper(&self, index: usize, helpers: &HashSet<Code>) -> bool {
        if !self.code(index + 1).is_any(b"(!") {
            return false;
        }
        if self.previous(index).is(b'.') {
            let receiver = self.text(index.saturating_sub(2));
            return matches!(receiver, b"self" | b"cls" | b"this");
        }
        helpers.contains(&self.code(index))
    }
}
