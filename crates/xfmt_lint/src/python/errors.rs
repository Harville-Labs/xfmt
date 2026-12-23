use crate::{Rule, code::word, token::Token};

use super::{Analysis, outline::Outline};

const RETHROWN: &str = "This only raises the error again. Delete the `except`, and the `try` if nothing else needs it.";
const FORGOTTEN: &str = "This creates an error and throws it away. Put `raise` in front.";
const TEXT: &str = "Only exceptions can be raised. Raise `ValueError(...)` or your own exception.";
const LONGEST_HEADER: usize = 64;

impl Analysis<'_> {
    /// Reports the first handler of a `try` whose handlers all do nothing but raise again.
    pub(super) fn check_rethrown(&mut self, at: usize, outline: &Outline) {
        if self.code(outline.next) != word::RAISE || self.follows_handler {
            return;
        }
        let indent = self.tokens[at].indent(self.source);
        let mut handler = at;
        loop {
            let Some(end) = self.end_of_rethrow(handler) else {
                return;
            };
            let indent_after = self.tokens.get(end).map(|next| next.indent(self.source));
            if indent_after.is_some_and(|after| after > indent) {
                return;
            }
            if self.code(end) != word::EXCEPT || indent_after != Some(indent) {
                break;
            }
            handler = end;
        }
        self.report(Rule::UselessCatch, at, RETHROWN);
    }

    /// The token after a handler that is only `raise`, or `raise` with the name it caught.
    fn end_of_rethrow(&self, handler: usize) -> Option<usize> {
        let mut colon = handler + 1;
        while !self.code(colon).is(b':') {
            if colon > handler + LONGEST_HEADER || colon >= self.tokens.len() {
                return None;
            }
            colon = self.after(colon);
        }
        let starts_line = |index: usize| self.tokens.get(index).is_none_or(Token::starts_line);
        let raise = colon + 1;
        if self.code(raise) != word::RAISE {
            return None;
        }
        if starts_line(raise + 1) {
            return Some(raise + 1);
        }
        let is_caught = self.code(colon - 2) == word::AS
            && self.code(raise + 1) == self.code(colon - 1)
            && starts_line(raise + 2);
        is_caught.then_some(raise + 2)
    }

    /// Checks a statement that is only a call such as `ValueError("...")`.
    pub(super) fn check_forgotten_raise(&mut self, at: usize, end: usize) {
        let open = at + 1;
        if self.code(open).is(b'(') && self.is_error(at) && self.brackets.close_of(open) + 1 == end
        {
            self.report(Rule::MissingRaise, at, FORGOTTEN);
        }
    }

    fn is_error(&self, index: usize) -> bool {
        let name = self.text(index);
        name.starts_with(|first: char| first.is_ascii_uppercase())
            && (name.ends_with("Error") || name.ends_with("Exception"))
    }

    pub(super) fn check_raised_text(&mut self, at: usize, end: usize) {
        let first = self.code(at + 1);
        let is_wrapped = first.is(b'(')
            && self.code(at + 2).is_string()
            && self.brackets.close_of(at + 1) + 1 == end;
        if first.is_string() || is_wrapped {
            self.report(Rule::RaisedText, at, TEXT);
        }
        let mut open = at + 1;
        while self.code(open).is_python_name() {
            open += 1 + usize::from(self.code(open + 1).is(b'.'));
        }
        if self.code(open).is(b'(') && self.is_error(open - 1) {
            self.note_splices(open + 1);
        }
    }
}
