use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const MISSING: &str = "Other files use this function, and nothing says what it returns. Add the type after the parameters: `function load(): Config {`.";
const TYPED: &[&str] = &["ts", "tsx", "mts", "cts"];
const LONGEST_GENERICS: usize = 128;

impl Analysis<'_> {
    /// Checks `export function load() {` and `export const load = () => ...`.
    pub(super) fn check_return_type(&mut self, export: usize) {
        let extension = self.input.path.extension().and_then(|end| end.to_str());
        let is_typed = extension.is_some_and(|extension| TYPED.contains(&extension));
        let name = self.input.path.file_name().and_then(|name| name.to_str());
        let is_route = name.is_some_and(|name| name.starts_with('+'));
        if !is_typed || is_route || self.is_declaration_file() || self.is_test(export) {
            return;
        }
        let mut at = export + 1;
        while matches!(self.code(at), word::DEFAULT | word::ASYNC) {
            at += 1;
        }
        let missing = match self.code(at) {
            word::FUNCTION => self.untyped_function(at + 1),
            word::CONST if self.code(at + 2).is(b'=') => self.untyped_arrow(at + 1),
            _ => None,
        };
        if let Some(name) = missing.filter(|&name| !self.is_component(name)) {
            self.report(Rule::MissingTypes, name, MISSING);
        }
    }

    fn untyped_function(&self, start: usize) -> Option<usize> {
        let name = start + usize::from(self.code(start).is(b'*'));
        let after_name = name + usize::from(self.code(name).is_word());
        let close = self.end_of_parameters(after_name)?;
        self.code(close + 1).is(b'{').then_some(name)
    }

    fn untyped_arrow(&self, name: usize) -> Option<usize> {
        let value = name + 2;
        let start = value + usize::from(self.code(value) == word::ASYNC);
        let arrow = if self.code(start).is_word() {
            start + 1
        } else {
            self.end_of_parameters(start)? + 1
        };
        (self.code(arrow) == Code::ARROW).then_some(name)
    }

    /// Finds the end of `<T>(value: T)`.
    fn end_of_parameters(&self, start: usize) -> Option<usize> {
        let mut depth = 0usize;
        for at in start..start + LONGEST_GENERICS {
            let code = self.code(at);
            if depth == 0 && code.is(b'(') {
                return self.close_of(at);
            }
            if code.is(b'<') {
                depth += 1;
            } else if code.is(b'>') {
                depth = depth.checked_sub(1)?;
            } else if depth == 0 {
                return None;
            }
        }
        None
    }

    /// Whether this is a component in JSX, which always returns an element.
    fn is_component(&self, name: usize) -> bool {
        let extension = self.input.path.extension();
        extension.is_some_and(|extension| extension == "tsx")
            && self
                .text(name)
                .starts_with(|first: char| first.is_ascii_uppercase())
    }
}
