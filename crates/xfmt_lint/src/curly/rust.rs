use crate::{
    Rule,
    code::{Code, word},
    fix::Edit,
};

use super::Analysis;

const COMPARED: &str = "Test the value itself instead of comparing it with `true` or `false`.";
const NEXT: &str =
    "Use `.find(...)`, which stops at the first match, instead of `.filter(...).next()`.";
const NTH: &str = "Use `.next()` instead of `.nth(0)`.";
const FORMAT: &str =
    "This `format!` has no placeholders. Use `\"...\".to_owned()`, or add the missing `{}`.";
const RETURN: &str = "The last expression is already the return value. Drop `return` and the `;`.";
const FIELD: &str = "Write the field name once.";
const MAX_DEPTH: usize = 64;

impl Analysis<'_> {
    pub(super) fn check_rust(&mut self, index: usize, code: Code) {
        if !self.state.guards.is_empty() {
            self.release_guard(index, code);
        }
        if code.is_word() && !code.is_listed() {
            self.check_field(index, code);
            return;
        }
        if matches!(code, Code::EQUAL | Code::NOT_EQUAL) {
            let after = self.code(index + 1);
            let is_bool = matches!(after, word::LOWER_TRUE | word::LOWER_FALSE);
            if is_bool && !self.code(index + 2).is_any(b".&|^") && self.code(index + 2) != word::AS
            {
                self.report(Rule::BoolComparison, index, COMPARED);
            }
            return;
        }
        match code {
            word::FILTER if self.is_method_call(index) => {
                let next = self.close_of(index + 1).map(|close| close + 2);
                if let Some(next) = next
                    && self.code(next) == word::NEXT
                    && self.is_method_call(next)
                    && self.code(next + 2).is(b')')
                {
                    self.report(Rule::FilterNext, index, NEXT);
                }
            }
            word::NTH if self.is_method_call(index) => {
                let is_zero = self.text(index + 2) == "0" && self.code(index + 3).is(b')');
                if is_zero {
                    self.report(Rule::NthZero, index, NTH);
                }
            }
            word::FORMAT if self.code(index + 1).is(b'!') => self.check_format(index),
            word::FN if self.code(index + 1).is_word() => self.check_final_return(index),
            word::VEC | word::STRING | word::PATH_BUF => self.check_parameter(index, code),
            word::UNWRAP => self.check_unwrap(index),
            word::SLEEP => self.check_sleep(index),
            word::LOCK | word::READ | word::WRITE => self.note_guard(index),
            word::IF => self.check_switched_off(index),
            word::CFG => self.check_test_branch(index),
            word::MAP_ERR => self.check_replaced_error(index),
            word::STATUS | word::OUTPUT => self.check_process(index, code),
            word::AWAIT => self.check_await(index),
            word::RETURN => self.check_question_mark(index),
            word::CREATE => self.check_truncate(index),
            word::CONST | word::STATIC => self.check_static_lifetime(index),
            _ if code.is(b'#') => self.check_attribute(index),
            _ if code.is(b'}') && !self.state.guards.is_empty() => self.close_guards(index),
            _ if code.is_word() => self.check_field(index, code),
            _ => {}
        }
    }

    fn check_field(&mut self, index: usize, code: Code) {
        if !self.code(index + 1).is(b':') {
            return;
        }
        let is_field = self.code(index + 2) == code
            && self.previous(index).is_any(b"{,")
            && self.code(index + 3).is_any(b",}");
        if is_field && self.is_in_value() && !self.text(index).starts_with('$') {
            let range = self.tokens[index].start()..self.tokens[index + 2].start();
            let is_safe = self.is_in_plain_value() && !self.input.layout.has_comment(range.clone());
            let edit = Edit::delete(range.start, range.end);
            let edits = if is_safe { vec![edit] } else { Vec::new() };
            self.report_with(Rule::RepeatedField, index, FIELD, edits);
        }
    }

    pub(super) fn is_method_call(&self, index: usize) -> bool {
        self.previous(index).is(b'.') && self.code(index + 1).is(b'(')
    }

    fn is_in_value(&self) -> bool {
        self.enclosing().is_some_and(|open| {
            let is_named = self.previous(open).is_word() || self.previous(open).is(b'>');
            self.code(open).is(b'{') && is_named && open > 1 && self.code(open - 2) != word::STRUCT
        })
    }

    fn check_format(&mut self, index: usize) {
        let is_whole = self.code(index + 2).is(b'(')
            && self.code(index + 3) == Code::STRING
            && self.code(index + 4).is(b')');
        if is_whole && !self.text(index + 3).contains(['{', '}']) {
            self.report(Rule::EmptyFormat, index, FORMAT);
        }
    }

    fn check_final_return(&mut self, index: usize) {
        let mut open = index + 1;
        while !self.code(open).is(b'{') {
            let code = self.code(open);
            let is_other = code == word::FN && open > index + 1 && self.code(open + 1).is_word();
            if code == Code::NONE || code.is_any(b";}") || is_other {
                return;
            }
            open = if code.is_any(b"([") {
                let Some(close) = self.close_of(open) else {
                    return;
                };
                close + 1
            } else {
                open + 1
            };
        }
        let Some(close) = self.close_of(open) else {
            return;
        };
        if !self.previous(close).is(b';') {
            return;
        }
        let mut at = close - 1;
        while at > open + 1 {
            let before = self.previous(at);
            let ends_value =
                before.is_any(b")]") || (before.is(b'}') && self.code(at).is_any(b";.?)"));
            at = if ends_value {
                self.partner(at - 1).unwrap_or(open)
            } else if before.is_any(b";{}") {
                break;
            } else {
                at - 1
            };
        }
        if self.code(at) == word::RETURN && !self.code(at + 1).is(b';') {
            let edits = self.without_return(at, close - 1);
            self.report_with(Rule::NeedlessReturn, at, RETURN, edits);
        }
    }

    /// Drops a `return` and its semicolon if nothing in the value has to be cleaned up. Before
    /// Rust 2024 that happens later for a last expression than for a `return`.
    fn without_return(&self, index: usize, semicolon: usize) -> Vec<Edit> {
        let is_simple = (index + 1..semicolon).all(|at| {
            let code = self.code(at);
            let wraps = code.is(b'(')
                && (at == index + 1
                    || self.previous(at).is_any(b"(,&")
                    || matches!(self.text(at - 1), "Ok" | "Err" | "Some"));
            let is_value = !code.opens() && !code.closes() && !code.is_any(b"!?*|-<>=;{}#$");
            let is_plain_word = !matches!(
                self.text(at),
                "move" | "async" | "unsafe" | "await" | "break" | "continue" | "return"
            );
            wraps || code.is(b')') || (is_value && is_plain_word)
        });
        let range = self.tokens[index].start()..self.tokens[semicolon].end();
        let follows_statement = self.previous(index).is_any(b";{}");
        if !is_simple
            || !follows_statement
            || self.is_in_macro()
            || self.input.layout.has_comment(range)
        {
            return Vec::new();
        }
        let semicolon = self.tokens[semicolon];
        vec![
            Edit::delete(self.tokens[index].start(), self.tokens[index + 1].start()),
            Edit::delete(semicolon.start(), semicolon.end()),
        ]
    }

    /// Whether this may be the text of a macro, which can read tokens in any way it likes.
    pub(super) fn is_in_macro(&self) -> bool {
        let opens_macro = |open: usize| {
            self.previous(open).is(b'!') || (open > 1 && self.previous(open - 1).is(b'!'))
        };
        self.open.len() > MAX_DEPTH || self.open.iter().any(|&open| opens_macro(open as usize))
    }

    /// Whether the braces around a field are those of a value, and not of a type or a macro.
    fn is_in_plain_value(&self) -> bool {
        let Some(open) = self.enclosing() else {
            return false;
        };
        let mut start = open - 1;
        while start > 2 && self.previous(start).is(b':') && self.code(start - 3).is_word() {
            start -= 3;
        }
        let before = self.previous(start);
        let starts_value = before.is_any(b"=(&|;") || matches!(before, Code::ARROW | word::RETURN);
        !self.is_in_macro() && (self.text(open - 1) == "Self" || starts_value)
    }
}
