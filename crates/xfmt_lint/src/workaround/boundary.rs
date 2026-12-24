use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Reader};

const CLAIMED: &str = "This only claims that the data has the type, and nothing checks it. Parse it with a schema, and take the type from there.";
const CAST: &str = "This turns off the type checker for the value. Give it its real type, or parse outside data with a schema.";
const MOST_GROUPS: usize = 3;
const LONGEST_TYPE: usize = 64;

impl Reader<'_> {
    pub(super) fn check_boundaries(&mut self) {
        for index in 1..self.tokens.len() {
            match self.language {
                Language::Python => {
                    if self.code(index) == word::CAST && self.casts_to_any(index) {
                        self.report(Rule::UntypedEscape, index, CAST);
                    }
                }
                Language::Script => {
                    if self.code(index) == word::AS
                        && self.code(index - 1).is(b')')
                        && self.is_outside_data(index - 1)
                        && !self.claims_little(index + 1)
                    {
                        self.report(Rule::UntypedEscape, index, CLAIMED);
                    }
                }
            }
        }
    }

    /// `cast(Any, value)` or `typing.cast(Any, value)`.
    fn casts_to_any(&self, index: usize) -> bool {
        let is_typing = !self.is_member(index) || matches!(self.text(index - 2), b"typing" | b"t");
        is_typing && self.reads(index + 1, &["(", "Any", ","])
    }

    /// Whether the call that ends at `close` reads a text or an answer from elsewhere.
    fn is_outside_data(&self, close: usize) -> bool {
        for close in (close.saturating_sub(MOST_GROUPS)..=close).rev() {
            let Some(callee) = self.open_of(close).and_then(|open| open.checked_sub(1)) else {
                return false;
            };
            let open = callee + 1;
            if self.text(callee) == b"json" && self.is_member(callee) {
                return open + 1 == close;
            }
            if self.text(callee) == b"parse" && self.is_member(callee) {
                let is_copy = self.reads(open + 1, &["JSON", ".", "stringify"]);
                return callee > 1 && self.text(callee - 2) == b"JSON" && !is_copy;
            }
            let is_group = !self.code(callee).is_word() || self.code(callee) == word::RETURN;
            if !is_group || !self.code(close - 1).is(b')') {
                return false;
            }
        }
        false
    }

    /// Whether the type is `{ a?: string; b?: string }`, so that the code has to look first.
    fn is_all_optional(&self, open: usize) -> bool {
        let Some(close) = self.close_of(open).filter(|_| self.code(open).is(b'{')) else {
            return false;
        };
        let mut index = open + 1;
        let mut has_field = false;
        while index < close {
            if self.code(index).is(b':') {
                if !self.code(index - 1).is(b'?') {
                    return false;
                }
                has_field = true;
            }
            index = self.end_of_group(index);
        }
        has_field && !self.code(close + 1).is(b'[')
    }

    /// The token after this one, or after the bracket that it opens.
    fn end_of_group(&self, index: usize) -> usize {
        let close = self.code(index).opens().then(|| self.close_of(index));
        close.flatten().unwrap_or(index) + 1
    }

    /// Whether the type leaves the parts open, as `Record<string, unknown>` does.
    fn claims_little(&self, start: usize) -> bool {
        if self.text(start) == b"Partial" || self.is_all_optional(start) {
            return true;
        }
        let mut depth = 0usize;
        for index in start..start + LONGEST_TYPE {
            let code = self.code(index);
            let is_end = code == Code::NONE || code.is_any(b";,=") || code.closes();
            if depth == 0 && is_end {
                return false;
            }
            if matches!(self.text(index), b"unknown" | b"const" | b"any") {
                return true;
            }
            depth += usize::from(code.opens() || code.is(b'<'));
            depth = depth.saturating_sub(usize::from(code.closes() || code.is(b'>')));
        }
        false
    }
}
