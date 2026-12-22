use crate::{
    Rule,
    code::{Code, word},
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

impl Analysis<'_> {
    pub(super) fn check_rust(&mut self, index: usize, code: Code) {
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
            _ if code.is_word() && self.code(index + 1).is(b':') => {
                let is_field = self.code(index + 2) == code
                    && self.previous(index).is_any(b"{,")
                    && self.code(index + 3).is_any(b",}");
                if is_field && self.is_in_value() && !self.text(index).starts_with('$') {
                    self.report(Rule::RepeatedField, index, FIELD);
                }
            }
            _ => {}
        }
    }

    fn is_method_call(&self, index: usize) -> bool {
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
            self.report(Rule::NeedlessReturn, at, RETURN);
        }
    }
}
