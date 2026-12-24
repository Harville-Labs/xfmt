use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
    place::Place,
};

use super::{Analysis, outline::Outline};

const SAME: &str = "Both sides are the same, so this checks nothing. Fix or delete one of them.";
const CONSTANT: &str = "This condition never changes. Fix it, or keep only the code that runs.";
const ALWAYS: &str = "Text after `or` is always true, so this condition is too. Compare each value: `a == b or a == c`.";
const REPEATED: &str = "An earlier branch has this same condition, so this one never runs. Delete it or fix the condition.";
const LONGEST_OPERAND: usize = 24;
const LONGEST_CHAIN: usize = 32;

/// The condition of a branch in a chain of `if` and `elif`.
#[derive(Debug, Clone)]
pub(super) struct Condition {
    indent: usize,
    tokens: Range<usize>,
}

impl Analysis<'_> {
    /// Checks the condition of the `if`, `elif` or `while` that opened the current block.
    pub(super) fn check_condition(&mut self, at: usize, outline: &Outline) {
        let end = outline.end;
        let keyword = self.code(at);
        if end == at + 2 {
            let is_wrong = match self.code(at + 1) {
                word::FALSE | word::NONE => true,
                Code::STRING => keyword != word::WHILE,
                Code::NUMBER => self.text(at + 1) == "0",
                _ => false,
            };
            if is_wrong && self.code(outline.next) != word::YIELD {
                self.report(Rule::ConstantCondition, at + 1, CONSTANT);
                return;
            }
        } else if self.code(at + 1) == word::FALSE && self.code(at + 2) == word::AND {
            self.report(Rule::ConstantCondition, at + 1, CONSTANT);
        } else if outline.is_combined {
            self.check_literal_operand(at + 1, end);
        }
        if keyword != word::WHILE {
            self.check_repeated_condition(keyword == word::IF, at + 1..end);
        }
    }

    fn check_literal_operand(&mut self, from: usize, end: usize) {
        let mut at = from;
        while at < end {
            let is_last = at + 2 >= end || self.code(at + 2) == word::OR;
            if self.code(at) == word::OR && is_last && self.is_truthy(at + 1) {
                self.report(Rule::ConstantCondition, at, ALWAYS);
                return;
            }
            at = self.after(at);
        }
    }

    fn is_truthy(&self, index: usize) -> bool {
        match self.code(index) {
            Code::STRING => !matches!(self.text(index), "\"\"" | "''"),
            Code::NUMBER => self.text(index).bytes().any(|byte| byte != b'0'),
            _ => false,
        }
    }

    fn check_repeated_condition(&mut self, starts_chain: bool, tokens: Range<usize>) {
        let indent = self.block().header_indent;
        let is_over = |condition: &mut Condition| {
            condition.indent > indent || (starts_chain && condition.indent == indent)
        };
        while self.conditions.pop_if(is_over).is_some() {}
        let is_repeated = !starts_chain
            && !tokens.clone().any(|index| self.code(index) == Code::WALRUS)
            && self
                .conditions
                .iter()
                .rev()
                .take_while(|earlier| earlier.indent == indent)
                .take(LONGEST_CHAIN)
                .any(|earlier| self.is_same(earlier.tokens.clone(), tokens.clone()));
        if is_repeated {
            self.report(Rule::DuplicateCase, tokens.start, REPEATED);
        }
        self.conditions.push(Condition { indent, tokens });
    }

    pub(super) fn is_same(&self, left: Range<usize>, right: Range<usize>) -> bool {
        left.len() == right.len()
            && left.zip(right).all(|(left, right)| {
                let code = self.code(left);
                code == self.code(right)
                    && (code.is_word()
                        || code.is_symbol()
                        || self.tokens[left].text(self.source)
                            == self.tokens[right].text(self.source))
            })
    }

    /// The token after this one, or after the bracket that it opens.
    pub(super) fn after(&self, index: usize) -> usize {
        if self.code(index).opens() {
            self.brackets.close_of(index) + 1
        } else {
            index + 1
        }
    }

    /// Checks `a.b == a.b` and `a < a`. A plain `a == a` tests for NaN.
    pub(super) fn check_same_path(&mut self, index: usize, from: usize, to: usize, code: Code) {
        let first = index + 1;
        if !self.code(first).is_python_name() {
            return;
        }
        let mut end = first + 1;
        while self.code(end).is(b'.') {
            end += 2;
        }
        let length = end - first;
        let may_test_nan = length == 1 && !code.is_any(b"<>");
        if !may_test_nan {
            self.report_same(index, first..end, from, to);
        }
    }

    /// Checks `a and a`, unless the operand calls something that may answer differently.
    pub(super) fn check_same_operand(&mut self, index: usize, from: usize, to: usize) {
        let mut end = index + 1;
        let mut outside = end;
        while end < to && end - index <= LONGEST_OPERAND {
            let code = self.code(end);
            if end >= outside {
                if is_edge(code) {
                    break;
                }
                outside = self.after(end);
            }
            let is_call = code.is(b'(') && self.code(end - 1).ends_python_operand();
            if is_call || matches!(code, Code::WALRUS | word::AWAIT) {
                return;
            }
            end += 1;
        }
        self.report_same(index, index + 1..end, from, to);
    }

    fn report_same(&mut self, index: usize, right: Range<usize>, from: usize, to: usize) {
        let Some(start) = index.checked_sub(right.len()) else {
            return;
        };
        let is_whole = start >= from
            && !right.is_empty()
            && self.code(index - 1) == self.code(right.end - 1)
            && (start == from || is_edge(self.code(start - 1)) || self.code(start - 1).opens())
            && (right.end >= to || is_edge(self.code(right.end)));
        if is_whole && self.is_same(start..index, right) && !Place::of(self.path).holds_test_code {
            self.report(Rule::SameOperands, index, SAME);
        }
    }
}

/// Whether a token ends an operand of `and` or `or`, or comes before one.
fn is_edge(code: Code) -> bool {
    code.closes()
        || code.is_any(b",=:")
        || matches!(
            code,
            word::AND | word::OR | word::IF | word::ELSE | word::FOR | Code::NONE | Code::WALRUS
        )
}
