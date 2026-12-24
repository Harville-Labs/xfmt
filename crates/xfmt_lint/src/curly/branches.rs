use crate::{
    Rule,
    code::{Code, word},
    proof::SWITCHED_OFF,
};

use super::Analysis;

impl Analysis<'_> {
    /// Checks `if false {` in Rust, and `if (0)` or `if (false)` in C and C++.
    pub(super) fn check_switched_off(&mut self, index: usize) {
        let value = index + 1 + usize::from(self.is_c());
        let is_off = |code: Code, text: &str| code == word::LOWER_FALSE || text == "0";
        let end = value + 1;
        let is_whole = if self.is_c() {
            self.code(index + 1).is(b'(') && self.code(end).is(b')')
        } else {
            self.code(end).is(b'{')
        };
        if !is_whole || !is_off(self.code(value), self.text(value)) {
            return;
        }
        let open = end + usize::from(self.is_c());
        let has_label = self.is_c() && self.code(open + 2).is(b':');
        let only_checks_types = self.close_of(open).is_some_and(|close| {
            self.code(open + 1) == word::FN || self.code(close + 1) == word::ELSE
        }) && !self.is_c();
        if !has_label && !only_checks_types && !self.is_test(index) && !self.is_in_macro() {
            self.report(Rule::ConstantCondition, index, SWITCHED_OFF);
        }
    }

    /// Checks `#if 0`.
    pub(super) fn check_disabled_section(&mut self, index: usize) {
        let is_off = self.code(index + 1) == word::IF
            && matches!(self.text(index + 2), "0" | "false")
            && self.end_of_line(index + 2) == index + 3;
        let Some(value) = self.tokens.get(index + 2).filter(|_| is_off) else {
            return;
        };
        let after = &self.input.source[value.end()..];
        let line = after.split(|&byte| byte == b'\n').next();
        let is_explained = line.is_some_and(|line| !line.trim_ascii().is_empty());
        let only_defines = self.code(index + 3).is(b'#');
        if !is_explained && !only_defines {
            self.report(Rule::ConstantCondition, index, SWITCHED_OFF);
        }
    }

    /// Checks `if cfg!(test)`, which makes a program behave differently in its own tests.
    pub(super) fn check_test_branch(&mut self, index: usize) {
        let is_question = self.code(index + 1).is(b'!')
            && self.code(index + 2).is(b'(')
            && self.code(index + 3) == word::TEST
            && self.code(index + 4).is(b')');
        let only_asserts = self.code(index + 5).is(b'{') && self.text(index + 6).contains("assert");
        if is_question
            && !only_asserts
            && !self.is_test(index)
            && !self.is_in_macro()
            && !crate::proof::names_tests(self.input.path)
        {
            self.report(Rule::TestOnlyBranch, index, crate::proof::TEST_ONLY);
        }
    }

    /// Checks `if (false)` and `false && a`, which switch code off by hand.
    pub(super) fn check_false(&mut self, index: usize) {
        let before = self.previous(index);
        let is_whole = before.is(b'(')
            && self.code(index + 1).is(b')')
            && index > 1
            && self.code(index - 2) == word::IF
            && !self.previous(index - 2).is(b'.');
        let is_first = self.code(index + 1).is(b'&')
            && self.code(index + 2).is(b'&')
            && (before.is_any(b"({[=,;?") || before == word::RETURN || before == Code::ARROW);
        if (is_whole || is_first) && !self.is_test(index) {
            self.report(Rule::ConstantCondition, index, SWITCHED_OFF);
        }
    }
}
