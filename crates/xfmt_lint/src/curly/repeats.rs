use crate::{
    Rule,
    code::{Code, word},
};

use super::{Analysis, Language};

const BRANCHES: &str = "Both branches do the same, so the condition has no effect. Fix the branch that is wrong, or drop the `if`.";
const CONDITION: &str = "An earlier `if` in this chain has the same condition, so this branch never runs. Fix the condition or delete the branch.";
const SAME: &str =
    "Both sides are the same, so the result never changes. Compare with the value you meant.";
const LONGEST_CONDITION: usize = 64;
const LONGEST_CHAIN: usize = 16;
const LONGEST_OPERAND: usize = 32;

impl Analysis<'_> {
    pub(super) fn check_else(&mut self, index: usize) {
        if !self.previous(index).is(b'}') {
            return;
        }
        let Some(first) = self.partner(index - 1) else {
            return;
        };
        if self.code(index + 1) == word::IF {
            self.check_repeated_condition(index, first);
            return;
        }
        if self.language == Language::TypeScript {
            return;
        }
        let Some(close) = self.close_of(index + 1) else {
            return;
        };
        let (ours, theirs) = (index + 2..close, first + 1..index - 1);
        if ours.is_empty() || !self.is_same(ours.clone(), theirs) || self.has_directive(ours) {
            return;
        }
        let text = self.tokens[first].start()..self.tokens[close].end();
        let is_expected = self.input.layout.has_comment(text)
            || self.is_test(index)
            || (self.language == Language::Rust && self.is_in_macro());
        if !is_expected
            && self
                .condition_before(first)
                .is_some_and(|(start, end)| !(start..end).any(|at| self.code(at) == word::LET))
        {
            self.report(Rule::IdenticalBranches, index, BRANCHES);
        }
    }

    pub(super) fn is_same(
        &self,
        left: std::ops::Range<usize>,
        right: std::ops::Range<usize>,
    ) -> bool {
        left.len() == right.len()
            && left.zip(right).all(|(one, other)| {
                let (Some(one), Some(other)) = (self.tokens.get(one), self.tokens.get(other))
                else {
                    return false;
                };
                one.code() == other.code()
                    && (one.code().is_word()
                        || one.text(self.input.source) == other.text(self.input.source))
            })
    }

    fn has_directive(&self, mut range: std::ops::Range<usize>) -> bool {
        self.language != Language::Rust
            && range.any(|at| self.code(at).is(b'#') && self.starts_line(at))
    }

    /// The tokens between an `if` and the block that it guards.
    fn condition_before(&self, body: usize) -> Option<(usize, usize)> {
        let mut at = body;
        for _ in 0..LONGEST_CONDITION {
            at = at.checked_sub(1)?;
            let code = self.code(at);
            if code == word::IF {
                return Some((at + 1, body));
            }
            if code.is_any(b";{") || code == word::ELSE {
                return None;
            }
            if code.closes() {
                at = self.partner(at)?;
            }
        }
        None
    }

    fn check_repeated_condition(&mut self, index: usize, mut earlier: usize) {
        let start = index + 2;
        let is_constant = matches!(self.code(start), word::LOWER_TRUE | word::LOWER_FALSE);
        if is_constant || self.is_test(index) {
            return;
        }
        let mut end = start;
        while !self.code(end).is(b'{') {
            if end > start + LONGEST_CONDITION || self.has_effect(end) {
                return;
            }
            end += 1;
        }
        for _ in 0..LONGEST_CHAIN {
            let Some((from, to)) = self.condition_before(earlier) else {
                return;
            };
            if self.is_same(start..end, from..to) {
                self.report(Rule::DuplicateCase, start, CONDITION);
                return;
            }
            let has_more =
                from > 3 && self.code(from - 2) == word::ELSE && self.code(from - 3).is(b'}');
            let Some(before) = self.partner(from.saturating_sub(3)).filter(|_| has_more) else {
                return;
            };
            earlier = before;
        }
    }

    /// Whether evaluating the token twice may give another result.
    fn has_effect(&self, index: usize) -> bool {
        let code = self.code(index);
        let is_call = code.is(b'(') && self.previous(index).is_word() && {
            let name = self.text(index - 1);
            let is_question = ["is_", "has_", "contains", "starts_with", "ends_with"]
                .iter()
                .any(|prefix| name.starts_with(prefix));
            self.previous(index) != word::IF && !is_question && name != "len" && name != "sizeof"
        };
        let is_step = code.is_any(b"+-") && self.code(index + 1) == code;
        is_call
            || is_step
            || code.is_any(b"=;}!") && !(code.is(b'!') && !self.previous(index).is_word())
            || matches!(code, Code::NONE | Code::UPDATE | word::LET)
    }

    pub(super) fn check_same_operands(&mut self, index: usize, code: Code) {
        let is_doubled = code.is_any(b"&|");
        let width = if is_doubled { 2 } else { 1 };
        if is_doubled && (self.code(index + 1) != code || self.previous(index) == code) {
            return;
        }
        let right = index + width;
        if !self.code(right).is_word() || self.is_test(index) {
            return;
        }
        let Some(length) = self.path_length(right) else {
            return;
        };
        let Some(left) = index.checked_sub(length) else {
            return;
        };
        let is_nan_test =
            length == 1 && matches!(code, Code::EQUAL | Code::NOT_EQUAL | Code::STRICT_EQUAL);
        let end = right + length;
        let after = self.code(end);
        let ends = after.is_any(b"),;{}?:")
            || (after.is_any(b"&|") && self.code(end + 1) == after)
            || after == Code::NONE;
        if ends
            && !is_nan_test
            && self.is_same(left..index, right..right + length)
            && self.starts_operand(left)
        {
            self.report(Rule::SameOperands, index, SAME);
        }
    }

    fn starts_operand(&self, index: usize) -> bool {
        let before = self.previous(index);
        before.is_any(b"(,;{}=")
            || (before.is_any(b"&|") && index > 1 && self.code(index - 2) == before)
            || matches!(before, word::RETURN | word::IF | word::WHILE)
    }

    /// Counts the tokens of a name with its fields and indexes, such as `a.b[0]`.
    pub(super) fn path_length(&self, start: usize) -> Option<usize> {
        let mut at = start;
        while at < start + LONGEST_OPERAND {
            if !self.code(at).is_word() && self.code(at) != Code::NUMBER {
                return None;
            }
            at += 1;
            while self.code(at).is(b'[') {
                let close = self.close_of(at)?;
                if close > at + 2 {
                    return None;
                }
                at = close + 1;
            }
            let is_pointer = self.code(at) == Code::ARROW && self.language != Language::Rust;
            if self.code(at).is(b'.') || is_pointer {
                at += 1;
            } else if self.code(at).is(b':') && self.code(at + 1).is(b':') {
                at += 2;
            } else {
                return Some(at - start);
            }
        }
        None
    }
}
