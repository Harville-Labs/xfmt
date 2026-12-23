use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
};

use super::Reader;

const ALWAYS: &str =
    "This is always true, so it checks nothing. Compare the result with the value you expect.";

impl Reader<'_> {
    pub(super) fn report_constant(&mut self, index: usize) {
        self.report(Rule::ConstantAssertion, index, ALWAYS);
    }

    /// Whether a condition holds whatever the code under test does.
    pub(super) fn is_always_true(&self, condition: Range<usize>) -> bool {
        let Range { start, end } = condition;
        if start >= end {
            return false;
        }
        if start + 1 == end {
            return self.is_truthy(start);
        }
        let last = end - 1;
        let ends_in_or = matches!(self.code(last), word::TRUE | word::LOWER_TRUE)
            && (self.code(last - 1) == word::OR
                || (last > 1 && self.code(last - 1).is(b'|') && self.code(last - 2).is(b'|')));
        if ends_in_or {
            return true;
        }
        if start + 3 == end && matches!(self.code(start + 1), Code::EQUAL | Code::STRICT_EQUAL) {
            return self.is_same_literal(&(start..start + 1), &(start + 2..end));
        }
        self.is_length_at_least_zero(start, end)
    }

    fn is_truthy(&self, index: usize) -> bool {
        match self.code(index) {
            word::TRUE | word::LOWER_TRUE => true,
            Code::NUMBER => self
                .text(index)
                .iter()
                .any(|byte| (b'1'..=b'9').contains(byte)),
            Code::STRING => self.text(index).len() > 2,
            _ => false,
        }
    }

    /// Whether this is `len(a) >= 0`, `a.len() >= 0` or `a.length >= 0`.
    fn is_length_at_least_zero(&self, start: usize, end: usize) -> bool {
        self.code(end - 2) == Code::AT_LEAST
            && self.text(end - 1) == b"0"
            && self.is_length(start..end - 2)
    }

    pub(super) fn is_length(&self, value: Range<usize>) -> bool {
        let Range { start, end } = value;
        if start + 2 >= end {
            return false;
        }
        if self.code(start) == word::LEN && self.code(start + 1).is(b'(') {
            return self.close_of(start + 1) == Some(end - 1);
        }
        let is_single = !(start..end).any(|at| self.code(at).is_any(b"-+*/,"));
        let is_method = self.code(end - 1).is(b')')
            && self.code(end - 2).is(b'(')
            && end > start + 4
            && matches!(self.text(end - 3), b"len" | b"size" | b"length");
        is_single && (is_method || self.text(end - 1) == b"length")
    }

    pub(super) fn is_same_literal(&self, left: &Range<usize>, right: &Range<usize>) -> bool {
        let is_literal = |code: Code| {
            matches!(
                code,
                Code::STRING
                    | Code::NUMBER
                    | word::TRUE
                    | word::FALSE
                    | word::NONE
                    | word::LOWER_TRUE
                    | word::LOWER_FALSE
                    | word::NULL
            )
        };
        left.len() == 1
            && right.len() == 1
            && is_literal(self.code(left.start))
            && self.text(left.start) == self.text(right.start)
    }
}
