use std::ops::Range;

use memchr::memmem;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Scan};

const PYTHON: &str = "This runs text as Python code. Read data with `ast.literal_eval` or `json.loads`, and pick a function by name from a dict.";
const NODE: &str = "This runs text as JavaScript code. Read data with `JSON.parse`, and pick a function by name from an object.";

impl Scan<'_> {
    pub(super) fn check_evaluation(&mut self, index: usize, code: Code) {
        let is_plain = !self.previous(index).is(b'.')
            && !matches!(self.previous(index), word::DEF | word::FUNCTION | word::GET);
        if !is_plain || !self.code(index + 1).is(b'(') {
            return;
        }
        match (self.language, code) {
            (Language::Python, word::EVAL | word::EXEC) => {
                let arguments = self.arguments(index + 1);
                let is_open = arguments
                    .first()
                    .is_some_and(|code| self.is_code(&code.value));
                let has_scope = arguments.get(1).is_some_and(|scope| {
                    let scope = &self.source[self.bytes(&scope.value)];
                    let is_compiled = self.text(arguments[0].value.end - 1).ends_with(b"code");
                    is_compiled || memmem::find(scope, b"__builtins__").is_none()
                });
                if is_open && !has_scope {
                    self.report(Rule::DynamicCode, index, PYTHON);
                }
            }
            (Language::TypeScript, word::EVAL) => {
                let is_method = self
                    .close_of(index + 1)
                    .is_some_and(|close| self.code(close + 1).is_any(b"{:"));
                let argument = self.first_argument(index + 1);
                if !is_method && argument.is_some_and(|code| self.is_code(&code)) {
                    self.report(Rule::DynamicCode, index, NODE);
                }
            }
            (Language::TypeScript, word::FUNCTION_CLASS) => {
                let body = self.arguments(index + 1).pop();
                if self.previous(index) == word::NEW
                    && body.is_some_and(|body| self.is_code(&body.value))
                {
                    self.report(Rule::DynamicCode, index, NODE);
                }
            }
            _ => {}
        }
    }

    /// Whether an argument is text that this file does not spell out.
    fn is_code(&self, argument: &Range<usize>) -> bool {
        if argument.is_empty() || self.code(argument.start).is(b'*') {
            return false;
        }
        if let Some(text) = self.built_text(argument.clone()) {
            return self.has_open_value(&text);
        }
        let text = self.source[self.bytes(argument)].trim_ascii();
        !text.starts_with(b"compile(") && self.is_open(&self.bytes(argument), argument.start)
    }
}
