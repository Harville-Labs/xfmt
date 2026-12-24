use crate::{
    Rule,
    code::{Code, word},
};

use super::{Analysis, Language};

const ASSIGNMENT: &str = "This assigns instead of comparing. Use a comparison, or add a second pair of parentheses if you mean to assign.";
const EMPTY: &str = "This block is empty. Write its body, or delete the branch.";
const SEMICOLON: &str =
    "This `;` ends the `if`, so the next block always runs. Delete the semicolon.";
const COLLAPSIBLE: &str = "Join the two conditions with `&&` to save a level of indentation.";
const LONELY: &str =
    "This `else` holds only an `if`. Write `else if` to save a level of indentation.";
const LONGEST_CONDITION: usize = 64;
const NEEDLESS: &str =
    "Use the condition itself, or its negation, instead of choosing between `true` and `false`.";
const TERNARY: &str = "Use the condition itself instead of choosing between `true` and `false`. Write `!!` or `!` in front if it needs converting.";

const SWITCHED_OFF: &str = "This condition never changes. Fix it, or keep only the code that runs.";

pub(super) struct Branch {
    pub(super) body: usize,
    close: usize,
}

impl Analysis<'_> {
    pub(super) fn check_condition(&mut self, index: usize) {
        self.check_assignment(index);
        if self.language == Language::Rust || !self.code(index + 1).is(b'(') {
            return;
        }
        let Some(close) = self.close_of(index + 1) else {
            return;
        };
        if self.code(close + 1).is(b';') && self.code(close + 2).is(b'{') {
            self.report(Rule::EmptyBlock, close + 1, SEMICOLON);
        }
        self.check_empty(index, close + 1);
    }

    /// Checks `if (false)` and `false && a`, which switch code off by hand.
    pub(super) fn check_switched_off(&mut self, index: usize) {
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

    pub(super) fn check_empty(&mut self, index: usize, open: usize) {
        let is_empty = self.code(open).is(b'{') && self.code(open + 1).is(b'}');
        if is_empty && !self.is_followed_by_comment(open) && self.language != Language::Rust {
            self.report(Rule::EmptyBlock, index, EMPTY);
        }
    }

    pub(super) fn check_assignment(&mut self, index: usize) {
        let open = index + 1;
        if self.language == Language::Rust || !self.code(open).is(b'(') {
            return;
        }
        let mut at = open + 1;
        while self.code(at).is(b'*') {
            at += 1;
        }
        if !self.code(at).is_word() || self.text(at) == "auto" {
            return;
        }
        loop {
            at += 1;
            let code = self.code(at);
            if code.is(b'=') {
                if self.has_more_parts(at, open) {
                    return;
                }
                self.report(Rule::AssignmentInCondition, at, ASSIGNMENT);
                return;
            }
            if code.is(b'.') || code == Code::ARROW {
                at += 1;
            } else if code.is(b'[')
                && let Some(close) = self.close_of(at)
            {
                at = close;
            } else {
                return;
            }
        }
    }

    fn has_more_parts(&self, from: usize, open: usize) -> bool {
        let end = self.close_of(open).unwrap_or(from);
        let mut at = from;
        while at < end && !self.code(at).is_any(b",;") {
            at = self.close_of(at).unwrap_or(at) + 1;
        }
        at < end
    }

    pub(super) fn branch(&self, index: usize) -> Option<Branch> {
        let mut body = index + 1;
        if self.language != Language::Rust {
            if !self.code(body).is(b'(') {
                return None;
            }
            body = self.close_of(body)? + 1;
        }
        while !self.code(body).is(b'{') {
            let code = self.code(body);
            let opens_other_block = matches!(
                code,
                word::LET
                    | word::MATCH
                    | word::UNSAFE
                    | word::IF
                    | word::LOOP
                    | word::ASYNC
                    | word::WHILE
                    | word::FOR
            );
            if self.language != Language::Rust || opens_other_block || code == Code::NONE {
                return None;
            }
            if code.is_any(b";}#") || code == Code::ARROW {
                return None;
            }
            body = if code.is_any(b"([") {
                self.close_of(body)? + 1
            } else {
                body + 1
            };
        }
        let close = self.close_of(body)?;
        Some(Branch { body, close })
    }

    pub(super) fn check_collapsible(&mut self, index: usize) {
        let Some(outer) = self.branch(index) else {
            return;
        };
        self.check_needless_bool(index, &outer);
        let inner = outer.body + 1;
        if self.code(inner) != word::IF
            || self.code(outer.close + 1) == word::ELSE
            || self.is_followed_by_comment(outer.body)
        {
            return;
        }
        if let Some(inner) = self.branch(inner)
            && inner.close + 1 == outer.close
            && !self.is_followed_by_comment(inner.close)
        {
            self.report(Rule::CollapsibleIf, outer.body + 1, COLLAPSIBLE);
        }
    }

    pub(super) fn check_lonely_if(&mut self, index: usize) {
        let open = index + 1;
        if !self.code(open).is(b'{')
            || !self.previous(index).is_any(b"};")
            || self.code(open + 1) != word::IF
            || self.is_followed_by_comment(open)
        {
            return;
        }
        let Some(end) = self.close_of(open) else {
            return;
        };
        let mut chain = open + 1;
        while let Some(branch) = self.branch(chain) {
            let next = branch.close + 1;
            if next == end {
                self.report(Rule::CollapsibleIf, open + 1, LONELY);
                return;
            }
            if self.code(next) != word::ELSE {
                return;
            }
            if self.code(next + 1) != word::IF {
                let is_last = self
                    .close_of(next + 1)
                    .is_some_and(|close| close + 1 == end);
                if is_last {
                    self.report(Rule::CollapsibleIf, open + 1, LONELY);
                }
                return;
            }
            chain = next + 1;
        }
    }

    fn check_needless_bool(&mut self, index: usize, branch: &Branch) {
        if self.language != Language::Rust || self.previous(index) == word::ELSE {
            return;
        }
        let first = self.code(branch.body + 1);
        let other = branch.close + 3;
        let second = self.code(other);
        let is_bool = |code: Code| matches!(code, word::LOWER_TRUE | word::LOWER_FALSE);
        let is_whole = branch.body + 2 == branch.close
            && self.code(branch.close + 1) == word::ELSE
            && self.code(other + 1).is(b'}');
        if is_whole && is_bool(first) && is_bool(second) && first != second {
            self.report(Rule::NeedlessBool, index, NEEDLESS);
        }
    }

    pub(super) fn check_ternary(&mut self, index: usize) {
        let (first, second) = (self.code(index + 1), self.code(index + 3));
        let is_bool = |code: Code| matches!(code, word::LOWER_TRUE | word::LOWER_FALSE);
        let is_whole = self.code(index + 2).is(b':') && !self.code(index + 4).is_any(b".[(");
        if is_whole
            && is_bool(first)
            && is_bool(second)
            && first != second
            && !self.is_type_test(index)
        {
            self.report(Rule::NeedlessBool, index, TERNARY);
        }
    }

    fn is_type_test(&self, question: usize) -> bool {
        if self.language != Language::TypeScript {
            return false;
        }
        let mut at = question;
        for _ in 0..LONGEST_CONDITION {
            let code = self.previous(at);
            if code == Code::NONE || code.is_any(b";=([{") {
                return false;
            }
            if code == word::EXTENDS {
                return true;
            }
            at -= 1;
            if code.is_any(b")]}") {
                at = self.partner(at).unwrap_or(at);
            }
        }
        true
    }
}
