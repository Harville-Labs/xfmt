use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const LOOSE: &str = "converts types before comparing. Use";
const VAR: &str = "`var` leaks out of its block. Use `const`, or `let` if it changes.";
const NAN: &str = "NaN never equals anything, itself included. Use `Number.isNaN(...)`.";
const EXECUTOR: &str =
    "An error thrown in an async executor is lost. Await first, then create the promise.";
const LONGEST_OPERAND: usize = 16;
const TYPES: &[&str] = &[
    "undefined",
    "object",
    "boolean",
    "number",
    "string",
    "function",
    "symbol",
    "bigint",
];

impl Analysis<'_> {
    pub(super) fn check_typescript(&mut self, index: usize, code: Code) {
        match code {
            Code::EQUAL | Code::NOT_EQUAL | Code::STRICT_EQUAL | Code::STRICT_NOT_EQUAL => {
                self.check_comparison(index, code);
            }
            word::VAR if !self.is_member(index) && !self.is_key(index) => self.check_var(index),
            word::NEW if self.code(index + 1) == word::PROMISE => self.check_executor(index),
            word::IMPORT if self.open.is_empty() && self.starts_line(index) => {
                self.imports.extend(self.read_import(index));
            }
            word::EXPORT if self.requires_types => self.check_return_type(index),
            word::LOWER_FALSE => self.check_false(index),
            Code::NUMBER if self.text(index) == "0" && self.code(index + 1).is(b')') => {
                self.check_false(index);
            }
            _ if code.is(b'?') => self.check_ternary(index),
            _ => {}
        }
    }

    fn check_comparison(&mut self, index: usize, code: Code) {
        let (left, right) = (self.previous(index), self.code(index + 1));
        if right == word::NAN_TITLE && !self.code(index + 2).is(b'.') {
            self.report(Rule::NanComparison, index, NAN);
            return;
        }
        if right == Code::STRING
            && self.follows_typeof(index)
            && let text = self.text(index + 1)
            && !TYPES.contains(&text.trim_matches(['"', '\'', '`']))
        {
            let message = format!("`typeof` never returns {text}. Fix the type name.");
            self.report(Rule::UnknownType, index + 1, message);
            return;
        }
        let is_empty = |code: Code| matches!(code, word::NULL | word::UNDEFINED);
        if is_empty(left) || is_empty(right) {
            return;
        }
        let (loose, strict) = match code {
            Code::EQUAL => ("==", "==="),
            Code::NOT_EQUAL => ("!=", "!=="),
            _ => return,
        };
        self.report(
            Rule::LooseEquality,
            index,
            format!("`{loose}` {LOOSE} `{strict}`."),
        );
    }

    fn follows_typeof(&self, index: usize) -> bool {
        let first = index.saturating_sub(LONGEST_OPERAND);
        for at in (first..index).rev() {
            let code = self.code(at);
            if code == word::TYPEOF {
                return at + 1 < index;
            }
            if !code.is_word() && !code.is(b'.') {
                return false;
            }
        }
        false
    }

    fn check_var(&mut self, index: usize) {
        let next = self.code(index + 1);
        let previous = self.previous(index);
        let starts_statement = self.starts_line(index)
            || previous.is_any(b";{}():")
            || matches!(previous, word::EXPORT | word::ELSE | word::DO);
        let is_ambient = self.previous(index) == word::DECLARE
            || self.is_declaration_file()
            || self
                .enclosing()
                .is_some_and(|open| self.previous(open) == word::GLOBAL);
        if (next.is_word() || next.is_any(b"[{"))
            && next != word::IN
            && starts_statement
            && !is_ambient
        {
            self.report(Rule::Var, index, VAR);
        }
    }

    pub(super) fn is_declaration_file(&self) -> bool {
        let name = self.input.path.file_name().and_then(|name| name.to_str());
        name.is_some_and(|name| {
            [".d.ts", ".d.mts", ".d.cts"]
                .iter()
                .any(|ending| name.ends_with(ending))
        })
    }

    fn check_executor(&mut self, index: usize) {
        let call = (index + 2..index + 10).find(|&at| self.code(at).is(b'('));
        if let Some(call) = call
            && self.code(call + 1) == word::ASYNC
        {
            self.report(Rule::AsyncExecutor, call + 1, EXECUTOR);
        }
    }
}
