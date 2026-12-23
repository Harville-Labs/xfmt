use crate::{
    Rule,
    code::{Code, word},
};

use super::{Analysis, Language};

const ONCE: &str = "This loop always stops in its first round. Fix the condition for leaving it, or drop the loop.";
const LONGEST_STATEMENT: usize = 64;

impl Analysis<'_> {
    pub(super) fn note_loop(&mut self, index: usize) {
        if self.language == Language::TypeScript {
            return;
        }
        let test = (index + 1..).find(|&at| !self.code(at).is(b'('));
        let is_endless = test.is_some_and(|test| {
            matches!(
                self.code(test),
                word::LOWER_TRUE | Code::NUMBER | word::TRUE
            )
        });
        let body = self
            .branch(index)
            .filter(|_| !is_endless)
            .map(|branch| branch.body);
        if let Some(body) = body {
            self.state.loops.push((body, index));
        }
    }

    pub(super) fn close_loop(&mut self, close: usize) {
        let Some(&(body, index)) = self.state.loops.last() else {
            return;
        };
        if self.partner(close) != Some(body) {
            return;
        }
        self.state.loops.pop();
        if self.state.last_continue > body {
            return;
        }
        let end = close - usize::from(self.previous(close).is(b';'));
        if let Some(start) = self.statement_before(end)
            && start > body
            && matches!(self.code(start), word::BREAK | word::RETURN)
        {
            self.report(Rule::SingleIteration, index, ONCE);
        }
    }

    /// The first token of the statement that ends before `end`.
    pub(super) fn statement_before(&self, end: usize) -> Option<usize> {
        let mut at = end;
        for _ in 0..LONGEST_STATEMENT {
            let before = self.previous(at);
            if before.is_any(b";{") || before == Code::NONE {
                return Some(at);
            }
            let ends_block = before.is(b'}') && !self.code(at).is_any(b";.?),") && at != end;
            if ends_block {
                return Some(at);
            }
            at = if before.closes() {
                self.partner(at - 1)?
            } else {
                at - 1
            };
        }
        None
    }
}
