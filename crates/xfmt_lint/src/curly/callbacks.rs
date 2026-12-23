use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const NOTHING: &str = "This callback never returns anything, so the result is a list of `undefined`. Return a value, or loop with `for ... of`.";
const NO_ANSWER: &str =
    "This callback never returns anything, so nothing ever matches. Return the condition.";

impl Analysis<'_> {
    pub(super) fn check_callbacks(&mut self, index: usize, code: Code) {
        if code.is(b'}') {
            self.check_answer(index);
        } else if matches!(code, word::RETURN | word::THROW) {
            self.last_exit = index;
        }
    }

    /// The method that gets the callback whose arrow or body is at a token.
    fn receiver(&self, index: usize) -> Option<usize> {
        let mut at = index.checked_sub(1)?;
        if self.code(at).is(b')') {
            at = self.partner(at)?;
        } else if !self.code(at).is_word() {
            return None;
        }
        let mut before = at.checked_sub(1)?;
        while matches!(self.code(before), word::FUNCTION | word::ASYNC) {
            before = before.checked_sub(1)?;
        }
        let method = before.checked_sub(1)?;
        let is_first = self.code(before).is(b'(') && self.previous(method).is(b'.');
        is_first.then_some(method)
    }

    fn check_answer(&mut self, close: usize) {
        let Some(open) = self.partner(close) else {
            return;
        };
        if self.last_exit > open || open + 1 == close {
            return;
        }
        let callback = if self.previous(open) == Code::ARROW {
            open - 1
        } else {
            open
        };
        let Some(method) = self.receiver(callback) else {
            return;
        };
        if self.code(method + 2) == word::ASYNC {
            return;
        }
        let message = match self.code(method) {
            word::MAP => NOTHING,
            word::FILTER | word::SOME | word::EVERY | word::FIND | word::FIND_INDEX => NO_ANSWER,
            _ => return,
        };
        self.report(Rule::MissingReturn, method, message);
    }
}
