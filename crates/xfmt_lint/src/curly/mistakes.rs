use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
    place::Place,
    placeholder::names,
};

use super::Analysis;

const SAME: &str = "Both sides are the same, so this checks nothing. Fix or delete one of them.";
const REPEATED: &str = "An earlier branch has this same condition, so this one never runs. Delete it or fix the condition.";
const RETHROWN: &str =
    "This only throws the error again. Delete the `catch`, and the `try` if there is no `finally`.";
const FORGOTTEN: &str = "This creates an error and throws it away. Put `throw` in front.";
const COMPARISON: &str =
    "This comparison does nothing on its own. Use the result, or delete the line.";
const UNCALLED: &str = "This matcher never runs, because nothing calls it. Add `()`.";
const PLAIN: &str =
    "stays as it is written, because only backticks fill in values. Use a template literal.";
const LONGEST_OPERAND: usize = 24;
const LONGEST_CHAIN: usize = 32;
const LOGS: &[&str] = &["log", "error", "warn", "info", "debug"];

impl Analysis<'_> {
    pub(super) fn check_mistakes(&mut self, index: usize, code: Code) {
        if code.is_word() {
            let is_keyword = || !self.is_member(index) && !self.is_key(index);
            match code {
                word::IF if self.previous(index) != word::ELSE && is_keyword() => {
                    self.check_chain(index);
                }
                word::CATCH if is_keyword() => self.check_rethrown(index),
                word::NEW if self.starts_statement(index) => self.check_forgotten_throw(index),
                word::EXPECT if self.starts_statement(index) => self.check_matcher(index),
                _ => {}
            }
            return;
        }
        match code {
            Code::STRING if self.previous(index).is(b'(') => self.check_plain_text(index),
            Code::EQUAL | Code::NOT_EQUAL | Code::STRICT_NOT_EQUAL => self.check_idle(index),
            Code::STRICT_EQUAL => {
                self.check_same_path(index);
                self.check_idle(index);
            }
            _ if code.is_any(b"&|") && self.code(index + 1) == code => {
                self.check_same_operand(index);
            }
            _ => {}
        }
    }

    fn is_same(&self, left: Range<usize>, right: Range<usize>) -> bool {
        left.len() == right.len()
            && left.zip(right).all(|(left, right)| {
                let (left, right) = (self.tokens[left], self.tokens[right]);
                left.code() == right.code()
                    && left.text(self.input.source) == right.text(self.input.source)
            })
    }

    /// Checks `a && a`, unless the operand may answer differently the second time.
    fn check_same_operand(&mut self, index: usize) {
        let first = index + 2;
        let mut end = first;
        let mut outside = first;
        while end < first + LONGEST_OPERAND {
            let code = self.code(end);
            if end >= outside {
                if is_edge(code) {
                    break;
                }
                outside = self.close_of(end).unwrap_or(end) + 1;
            }
            let previous = self.code(end - 1);
            let is_call = code.is(b'(') && (previous.is_word() || previous.is_any(b")]>"));
            let is_changed = matches!(code, Code::UPDATE | Code::ARROW | word::AWAIT)
                || code.is(b'=')
                || (code.is_any(b"+-") && previous == code);
            if is_call || is_changed || code == Code::NONE {
                return;
            }
            end += 1;
        }
        self.report_same(index, first..end);
    }

    fn check_same_path(&mut self, index: usize) {
        let mut end = index + 2;
        while self.code(end).is(b'.') {
            end += 2;
        }
        let is_path = self.code(index + 1).is_word() && end > index + 2;
        if is_path && !Place::of(self.input.path).holds_test_code {
            self.report_same(index, index + 1..end);
        }
    }

    fn report_same(&mut self, index: usize, right: Range<usize>) {
        let Some(start) = index.checked_sub(right.len()) else {
            return;
        };
        let before = self.previous(start);
        let is_whole = !right.is_empty()
            && is_edge(self.code(right.end))
            && (is_edge(before) || before.is_any(b"([{=") || before == word::RETURN);
        if is_whole && self.is_same(start..index, right) {
            self.report(Rule::SameOperands, index, SAME);
        }
    }

    /// Looks for a condition that comes twice in a chain of `if` and `else if`.
    fn check_chain(&mut self, first: usize) {
        let mut seen: Vec<Range<usize>> = Vec::new();
        let mut at = first;
        while seen.len() < LONGEST_CHAIN {
            let Some(close) = self.close_of(at + 1).filter(|_| self.code(at + 1).is(b'(')) else {
                return;
            };
            let condition = at + 2..close;
            let body = self.close_of(close + 1);
            let next = body.map(|body| body + 1);
            let next = next.filter(|&next| {
                self.code(close + 1).is(b'{')
                    && self.code(next) == word::ELSE
                    && self.code(next + 1) == word::IF
            });
            if seen.is_empty() && next.is_none() {
                return;
            }
            let is_repeated = seen
                .iter()
                .any(|earlier| self.is_same(earlier.clone(), condition.clone()));
            if is_repeated && !self.changes_something(condition.clone()) {
                self.report(Rule::DuplicateCase, condition.start, REPEATED);
            }
            seen.push(condition);
            let Some(next) = next else {
                return;
            };
            at = next + 1;
        }
    }

    fn changes_something(&self, mut range: Range<usize>) -> bool {
        range.any(|at| {
            let code = self.code(at);
            code.is_any(b"(=")
                || code == Code::UPDATE
                || (code.is_any(b"+-") && self.code(at + 1) == code)
        })
    }

    fn check_rethrown(&mut self, index: usize) {
        let name = self.code(index + 2);
        let body = index + 4;
        let is_whole = self.code(index + 1).is(b'(')
            && self.code(index + 3).is(b')')
            && self.code(body).is(b'{')
            && self.code(body + 1) == word::THROW
            && self.code(body + 2) == name;
        let end = body + 3 + usize::from(self.code(body + 3).is(b';'));
        if is_whole && self.code(end).is(b'}') {
            self.report(Rule::UselessCatch, index, RETHROWN);
        }
    }

    fn check_forgotten_throw(&mut self, index: usize) {
        let name = self.text(index + 1);
        let is_error = name.ends_with("Error") || name.ends_with("Exception");
        if !is_error || !self.code(index + 2).is(b'(') {
            return;
        }
        let end = self.close_of(index + 2).map(|close| close + 1);
        if end.is_some_and(|end| self.code(end).is_any(b";}")) {
            self.report(Rule::MissingRaise, index, FORGOTTEN);
        }
    }

    /// Checks a statement such as `expect(a).toBeNull;`.
    fn check_matcher(&mut self, index: usize) {
        let mut at = self.close_of(index + 1).unwrap_or(index) + 1;
        while self.code(at).is(b'.') && self.code(at + 1).is_word() {
            at += 2;
        }
        let matcher = self.text(at - 1).strip_prefix("to").unwrap_or_default();
        let is_matcher = matcher.starts_with(|first: char| first.is_ascii_uppercase());
        if is_matcher && self.code(at).is(b';') {
            self.report(Rule::UselessExpression, at - 1, UNCALLED);
        }
    }

    /// Checks a statement that is only a comparison, such as `a.b === c;`.
    fn check_idle(&mut self, index: usize) {
        if !self.ends_with_operand(index + 1) || self.is_in_parentheses() {
            return;
        }
        let mut first = index.saturating_sub(1);
        while first > 1 && self.previous(first).is(b'.') {
            first -= 2;
        }
        if self.code(first).is_word() && self.starts_statement(first) {
            self.report(Rule::UselessExpression, index, COMPARISON);
        }
    }

    fn is_in_parentheses(&self) -> bool {
        self.enclosing()
            .is_some_and(|open| self.code(open).is(b'('))
    }

    /// Whether a name or a literal is all that is left of the statement.
    fn ends_with_operand(&self, first: usize) -> bool {
        let mut end = first + 1;
        while self.code(end).is(b'.') {
            end += 2;
        }
        let code = self.code(first);
        let is_operand = code.is_word() || code.is_string() || code == Code::NUMBER;
        is_operand && self.code(end).is(b';')
    }

    /// Checks `"... ${name}"` in an error or a log line.
    fn check_plain_text(&mut self, index: usize) {
        let bytes = self.tokens[index].text(self.input.source);
        if index < 3 || memchr::memchr(b'$', bytes).is_none() {
            return;
        }
        let callee = self.text(index - 2);
        let is_shown = callee.ends_with("Error")
            || (LOGS.contains(&callee)
                && index > 3
                && self.code(index - 3).is(b'.')
                && self.code(index - 4) == word::CONSOLE);
        let text = self.text(index);
        if !is_shown || text.starts_with('`') {
            return;
        }
        if let Some(name) = names(text, "${").first() {
            let message = format!("`${{{name}}}` {PLAIN}");
            self.report(Rule::MissingInterpolation, index, message);
        }
    }
}

/// Whether a token ends an operand of `&&` or `||`, or comes before one.
fn is_edge(code: Code) -> bool {
    code.is_any(b"&|)]},;?:") || code == Code::NONE
}
