use crate::{
    Rule,
    code::{Code, word},
};

use super::{Analysis, Language};

const GUARD: &str =
    "Including this header twice redefines its types. Put `#pragma once` on the first line.";
const NAMESPACE: &str =
    "This changes name lookup in every file that includes this header. Qualify the names instead.";
const VSPRINTF_ARGUMENTS: usize = 3;
const MEMSET: &str =
    "The last argument is the length, so this clears nothing. Swap the last two arguments.";
const REALLOC: &str = "If `realloc` fails, this loses the only pointer to the old memory. Keep the result in a second variable and check it first.";
const LONGEST_FORMAT: usize = 32;
const CATCH: &str =
    "Catch by `const &`. Catching by value copies the exception and slices derived types.";

impl Analysis<'_> {
    pub(super) fn check_c(&mut self, index: usize, code: Code) {
        match code {
            word::GETS | word::STRCPY | word::STRCAT | word::SPRINTF | word::VSPRINTF => {
                self.check_unbounded(index, code)
            }
            word::MEMSET if self.is_plain_call(index) => self.check_memset(index),
            word::USING
                if self.code(index + 1) == word::NAMESPACE
                    && self.is_header()
                    && self.text(index + 2) != "metal"
                    && self.enclosing().is_none() =>
            {
                self.report(Rule::HeaderNamespace, index, NAMESPACE);
            }
            word::ASSERT if self.is_plain_call(index) => self.check_effects_in_assert(index),
            word::REALLOC => self.check_realloc(index),
            word::SCANF | word::SSCANF | word::FSCANF => self.check_scanf(index),
            word::CATCH if self.language == Language::Cpp => self.check_catch(index),
            word::IF => self.check_switched_off(index),
            _ if code.is(b'?') => self.check_ternary(index),
            _ => {}
        }
    }

    fn is_plain_call(&self, index: usize) -> bool {
        let previous = self.previous(index);
        let is_declared = previous.is(b'*')
            || (previous.is_word() && !matches!(previous, word::RETURN | word::ELSE | word::DO));
        let is_method = self.is_member(index)
            || (previous.is(b':') && index >= 3 && self.code(index - 3) != word::STD);
        self.code(index + 1).is(b'(') && !is_declared && !is_method
    }

    fn check_unbounded(&mut self, index: usize, code: Code) {
        if !self.is_plain_call(index)
            || (code == word::VSPRINTF && self.count_arguments(index + 1) != VSPRINTF_ARGUMENTS)
        {
            return;
        }
        let better = match code {
            word::GETS => "`fgets(buffer, size, stdin)`",
            word::STRCPY | word::STRCAT => "`snprintf(buffer, size, ...)`",
            word::SPRINTF => "`snprintf`",
            _ => "`vsnprintf`",
        };
        let name = self.text(index);
        let message = format!("`{name}` can write past the end of the buffer. Use {better}.");
        self.report(Rule::UnboundedWrite, index, message);
    }

    fn check_realloc(&mut self, index: usize) {
        if !self.code(index + 1).is(b'(') {
            return;
        }
        let Some(length) = self.path_length(index + 2) else {
            return;
        };
        if !self.code(index + 2 + length).is(b',') {
            return;
        }
        let mut at = index;
        while at > 0 && self.previous(at).is(b')') {
            let Some(open) = self.partner(at - 1) else {
                return;
            };
            at = open;
        }
        let is_kept = self.previous(at).is(b'=')
            && at > length + 1
            && self.is_same(at - 1 - length..at - 1, index + 2..index + 2 + length)
            && self.code(at - 2 - length).is_any(b";{})");
        if is_kept {
            self.report(Rule::LostRealloc, index, REALLOC);
        }
    }

    fn check_scanf(&mut self, index: usize) {
        let close = self
            .close_of(index + 1)
            .filter(|_| self.is_plain_call(index));
        let Some(close) = close else {
            return;
        };
        let format = (index + 2..close)
            .take(LONGEST_FORMAT)
            .find(|&at| self.code(at) == Code::STRING);
        if format.is_some_and(|at| self.text(at).contains("%s")) {
            let name = self.text(index);
            let message = format!(
                "`%s` in `{name}` can write past the end of the buffer. Give the width, as in `%63s`."
            );
            self.report(Rule::UnboundedWrite, index, message);
        }
    }

    fn count_arguments(&self, open: usize) -> usize {
        let close = self.close_of(open).unwrap_or(open);
        let mut commas = 0;
        let mut at = open + 1;
        while at < close {
            commas += usize::from(self.code(at).is(b','));
            at = self.close_of(at).unwrap_or(at) + 1;
        }
        commas + 1
    }

    fn check_memset(&mut self, index: usize) {
        let Some(close) = self.close_of(index + 1) else {
            return;
        };
        let clears_nothing = self.previous(close) == Code::NUMBER
            && self.text(close - 1) == "0"
            && self.code(close - 2).is(b',');
        if clears_nothing && !self.code(close - 4).is(b',') {
            self.report(Rule::MemsetLength, index, MEMSET);
        }
    }

    fn check_catch(&mut self, index: usize) {
        let Some(close) = self.close_of(index + 1) else {
            return;
        };
        let caught = index + 2..close;
        let is_by_value = caught
            .clone()
            .all(|at| self.code(at).is_word() || self.code(at).is(b':'));
        let is_class = caught.clone().any(|at| {
            let name = self.text(at);
            name.ends_with("exception") || name.ends_with("error") || name.ends_with("Exception")
        });
        if is_by_value && is_class {
            self.report(Rule::CatchByValue, index, CATCH);
        }
    }

    fn is_header(&self) -> bool {
        let extension = self.input.path.extension();
        extension.is_some_and(|extension| {
            ["h", "hh", "hpp", "hxx"]
                .iter()
                .any(|header| extension == *header)
        })
    }

    pub(super) fn check_header(&mut self) {
        if !self.is_header() {
            return;
        }
        let mut in_directive = false;
        for index in 0..self.tokens.len() {
            if self.starts_line(index) {
                in_directive = self.code(index).is(b'#');
            }
            if self.is_conditional(index) || self.includes_once(index) {
                return;
            }
            if !in_directive && self.defines_type(index) {
                self.report(Rule::IncludeGuard, 0, GUARD);
                return;
            }
        }
    }

    fn includes_once(&self, index: usize) -> bool {
        let is_pragma = self.code(index + 1) == word::PRAGMA && self.code(index + 2) == word::ONCE;
        let is_objective_c = self.code(index + 1) == word::IMPORT;
        self.code(index).is(b'#') && (is_pragma || is_objective_c)
    }

    fn is_conditional(&self, index: usize) -> bool {
        let tests = matches!(self.code(index + 1), word::IF | word::IFDEF | word::IFNDEF);
        self.code(index).is(b'#')
            && tests
            && !(index + 2..index + 5).any(|at| self.text(at) == "__cplusplus")
    }

    fn defines_type(&self, index: usize) -> bool {
        let is_type = matches!(
            self.code(index),
            word::STRUCT | word::ENUM | word::CLASS | word::UNION_TYPE
        );
        let has_name = self.code(index + 1).is_word();
        is_type && self.code(index + 1 + usize::from(has_name)).is(b'{')
    }
}
