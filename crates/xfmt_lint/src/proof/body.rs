use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Reader};

pub(crate) const EMPTY: &str =
    "This test does nothing, so it always passes. Write it, or delete it.";
pub(crate) const UNCHECKED: &str = "This test runs code and checks nothing about it. Check the result. If it only has to finish, say so in the name, as in `exports_without_error`.";
const PRINTS: &str =
    "This test prints its result and checks nothing. Compare the result with the value you expect.";

impl Reader<'_> {
    pub(super) fn check_body(&mut self, at: usize, name: usize, body: Range<usize>) {
        if self.is_empty(&body) {
            if matches!(self.language, Language::Python | Language::Script) {
                self.report(Rule::EmptyTest, at, EMPTY);
            }
            return;
        }
        if self.may_check(body.clone()) {
            return;
        }
        if self.ends_in_print(&body) {
            self.report(Rule::EmptyTest, at, PRINTS);
        } else if !self.is_for_the_compiler(&body) && !self.says_it_only_finishes(name, &body) {
            self.report(Rule::MissingAssertion, at, UNCHECKED);
        }
    }

    pub(super) fn is_empty(&self, body: &Range<usize>) -> bool {
        body.clone().all(|index| {
            let code = self.code(index);
            let is_docstring =
                self.language == Language::Python && index == body.start && code == Code::STRING;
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
            Language::Rust | Language::Cpp => false,
        };
        let arguments = open + 1..end - 1;
        let has_value = arguments.clone().any(|index| self.code(index).is_word());
        let goes_elsewhere = arguments.clone().any(|index| self.text(index) == b"file");
        prints && has_value && !goes_elsewhere
    }
}
