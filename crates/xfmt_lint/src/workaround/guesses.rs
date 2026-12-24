use crate::{Rule, code::word};

use super::Reader;

const GUESSED: &str =
    "This tries names until one fits. Look up which attribute the object has, and read that one.";
const FEWEST_GUESSES: usize = 3;

impl Reader<'_> {
    /// Checks `getattr(a, "b", None) or getattr(a, "c", None) or getattr(a, "d", None)`.
    pub(super) fn check_guesses(&mut self) {
        let mut index = 0;
        while index < self.tokens.len() {
            let mut end = index;
            let mut guesses = 0;
            while let Some(after) = self.guess(end, index) {
                guesses += 1;
                end = after;
                if self.code(end) != word::OR {
                    break;
                }
                end += 1;
            }
            if guesses >= FEWEST_GUESSES {
                self.report(Rule::GuessedAttribute, index, GUESSED);
            }
            index = end.max(index + 1);
        }
    }

    /// The end of a `getattr(a, "b", None)` that asks the same object as the one at `first`.
    fn guess(&self, at: usize, first: usize) -> Option<usize> {
        let is_whole = self.code(at) == word::GETATTR
            && self.code(at + 2) == self.code(first + 2)
            && self.reads(at + 3, &[",", "", ","])
            && self.reads(at + 7, &[")"]);
        is_whole.then_some(at + 8)
    }
}
