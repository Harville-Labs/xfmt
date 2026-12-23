use crate::{
    Rule,
    code::{Code, word},
    fix::Edit,
};

use super::Analysis;

const LIFETIME: &str = "Drop `'static`, which every reference in a constant has anyway.";
const LONGEST_TYPE: usize = 64;
const MAX_SIGNATURES: usize = 64;

impl Analysis<'_> {
    /// Checks a parameter such as `name: &Vec<T>`, from the name of its type.
    pub(super) fn check_parameter(&mut self, index: usize, code: Code) {
        let has_lifetime = index > 2 && self.code(index - 2).is(b'\'');
        let Some(reference) = index.checked_sub(1 + 2 * usize::from(has_lifetime)) else {
            return;
        };
        if !self.code(reference).is(b'&') || !self.previous(reference).is(b':') {
            return;
        }
        let ends = self.code(index + 1).is_any(b",)");
        let better = match code {
            word::VEC if self.code(index + 1).is(b'<') => "&[...]",
            word::STRING if ends => "&str",
            word::PATH_BUF if ends => "&Path",
            _ => return,
        };
        let Some(name) = self.function_with(reference) else {
            return;
        };
        if !self.is_test(index) && !self.is_in_trait() && !self.needs_exact_type(name) {
            let message =
                format!("Take `{better}` instead, so that callers can pass more kinds of value.");
            self.report(Rule::OwnedParameter, reference, message);
        }
    }

    /// The name of the function whose parameters this token is among.
    fn function_with(&self, index: usize) -> Option<usize> {
        let open = self.enclosing().filter(|&open| self.code(open).is(b'('))?;
        let mut at = open.min(index);
        for _ in 0..LONGEST_TYPE {
            at = at.checked_sub(1)?;
            if self.code(at) == word::FN {
                return self.code(at + 1).is_word().then_some(at + 1);
            }
            if self.code(at).is_any(b";{}") {
                return None;
            }
        }
        None
    }

    /// Whether the function is passed on by name, as in `map(name)`, or relies on the exact type in
    /// `unsafe` code.
    fn needs_exact_type(&mut self, name: usize) -> bool {
        self.state.signatures += 1;
        if self.state.signatures > MAX_SIGNATURES {
            return true;
        }
        let mut body = name + 1;
        while !self.code(body).is_any(b"{;}") && self.code(body) != Code::NONE {
            body += 1;
        }
        let end = self.close_of(body).unwrap_or(body);
        let code = self.code(name);
        (body..end).any(|at| self.code(at) == word::UNSAFE)
            || (0..self.tokens.len())
                .any(|at| self.code(at) == code && at != name && self.code(at + 1).is_any(b"),;"))
    }

    /// Whether the braces around this belong to an `impl` of a trait or to a trait itself.
    fn is_in_trait(&self) -> bool {
        let block = self.open.iter().rev().nth(1);
        block.is_some_and(|&open| self.has_header(open as usize, &["for", "trait"]))
    }

    /// Whether `'static` is needed here: in a trait, an `impl` or an `extern` block.
    fn needs_lifetime(&self) -> bool {
        self.enclosing()
            .is_some_and(|open| self.has_header(open, &["impl", "trait", "extern"]))
    }

    /// Whether one of the words comes before the brace that opens a block.
    fn has_header(&self, open: usize, words: &[&str]) -> bool {
        let mut at = open;
        for _ in 0..LONGEST_TYPE {
            let before = self.previous(at);
            let is_function = before == word::FN && self.code(at).is_word();
            if before.is_any(b";}{") || before == Code::NONE || is_function {
                return false;
            }
            if words.contains(&self.text(at - 1)) {
                return true;
            }
            at = if before.closes() {
                self.partner(at - 1).unwrap_or(at - 1)
            } else {
                at - 1
            };
        }
        true
    }

    pub(super) fn check_static_lifetime(&mut self, index: usize) {
        let name = index + 1 + usize::from(self.code(index + 1) == word::MUT);
        if !self.code(name).is_word()
            || !self.code(name + 1).is(b':')
            || self.previous(index).is(b'\'')
        {
            return;
        }
        let mut edits = Vec::new();
        let mut at = name + 2;
        loop {
            let code = self.code(at);
            if code.is(b'[') {
                at += 1;
                continue;
            }
            let is_static =
                code.is(b'&') && self.code(at + 1).is(b'\'') && self.code(at + 2) == word::STATIC;
            if !is_static {
                break;
            }
            edits.push(Edit::delete(
                self.tokens[at + 1].start(),
                self.tokens
                    .get(at + 3)
                    .map_or(0, crate::token::Token::start),
            ));
            at += 3;
        }
        if edits.is_empty() || self.needs_lifetime() || self.is_in_macro() {
            return;
        }
        let is_safe = edits.iter().all(|edit| {
            edit.start < edit.end && !self.input.layout.has_comment(edit.start..edit.end)
        });
        let edits = if is_safe { edits } else { Vec::new() };
        self.report_with(Rule::StaticLifetime, index, LIFETIME, edits);
    }
}
