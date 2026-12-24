use std::{ops::Range, path::Path};

use crate::{
    Rule,
    code::{Code, word},
};

use super::Reader;

const ONLY_CATCH: &str = "This passes when nothing is thrown. Use `expect(() => ...).toThrow(...)`, or `await expect(...).rejects.toThrow(...)`.";
const UNAWAITED: &str =
    "The test ends before this is checked. Put `await` in front, and make the test `async`.";
const LONGEST_CATCH: usize = 16;

impl Reader<'_> {
    pub(super) fn script(&mut self, path: &Path) {
        let name = path.file_name().and_then(|name| name.to_str());
        let is_collected =
            name.is_some_and(|name| name.contains(".test.") || name.contains(".spec."));
        let mut test_end = 0;
        let mut at = 0;
        while at < self.tokens.len() {
            match self.code(at) {
                word::EXPECT if self.code(at + 1).is(b'(') => self.check_expect(at),
                word::ASSERT => self.check_node_assert(at),
                word::TEST | word::IT
                    if is_collected && at >= test_end && !self.previous(at).is(b'.') =>
                {
                    if let Some((title, close)) = self.script_test(at) {
                        test_end = close;
                        self.check_script_test(at, title, title + 1..close);
                    }
                }
                _ => {}
            }
            at += 1;
        }
    }

    /// The title and the closing bracket of `test("...", ...)`, `it.each(...)("...", ...)`.
    fn script_test(&self, at: usize) -> Option<(usize, usize)> {
        let mut open = at + 1;
        while self.code(open).is(b'.') {
            if !matches!(
                self.text(open + 1),
                b"each" | b"only" | b"concurrent" | b"sequential"
            ) {
                return None;
            }
            open += 2;
        }
        if open > at + 1 && self.code(open).is(b'(') && self.code(open + 1) != Code::STRING {
            open = self.close_of(open)? + 1;
        }
        let has_title = self.code(open).is(b'(')
            && self.code(open + 1) == Code::STRING
            && self.code(open + 2).is(b',');
        has_title.then_some(())?;
        Some((open + 1, self.close_of_test(open)?))
    }

    fn check_script_test(&mut self, at: usize, title: usize, arguments: Range<usize>) {
        let Some(open) = self.body_of_callback(arguments) else {
            return;
        };
        let Some(close) = self.close_of_test(open) else {
            return;
        };
        let body = open + 1..close;
        self.check_wait(title, body.clone());
        if self.uses_test_context(open, body.clone()) {
            return;
        }
        if self.checks_only_in_catch(body.clone()) {
            self.report(Rule::EmptyTest, at, ONLY_CATCH);
        } else {
            self.check_body(at, title, body);
        }
    }

    /// The brace that opens the body of the function among these arguments.
    fn body_of_callback(&self, arguments: Range<usize>) -> Option<usize> {
        let mut depth = 0usize;
        for at in arguments {
            let code = self.code(at);
            let is_arrow = code == Code::ARROW;
            if depth == 0 && (is_arrow || code == word::FUNCTION) {
                let mut open = at + 1;
                if !is_arrow {
                    open += usize::from(self.code(open).is_word());
                    open = self.close_of(open)? + 1;
                }
                return self.code(open).is(b'{').then_some(open);
            }
            depth += usize::from(code.opens());
            depth = depth.saturating_sub(usize::from(code.closes()));
        }
        None
    }

    /// Whether the test calls the object that its runner passes in, as in `t => t.is(...)`.
    fn uses_test_context(&self, open: usize, body: Range<usize>) -> bool {
        let is_arrow = self.previous(open) == Code::ARROW;
        let end = open - usize::from(is_arrow);
        let parameter = end - 1 - usize::from(self.previous(end).is(b')'));
        let context = self.code(parameter);
        context.is_word()
            && body
                .into_iter()
                .any(|at| self.code(at) == context && self.code(at + 1).is(b'.'))
    }

    fn checks_only_in_catch(&self, body: Range<usize>) -> bool {
        let is_catch = |at: usize| self.code(at) == word::CATCH && !self.previous(at).is(b'.');
        if !body.clone().any(is_catch) {
            return false;
        }
        let mut has_check = false;
        let mut others = Vec::new();
        let mut at = body.start;
        while at < body.end {
            if is_catch(at) {
                let open = (at..at + LONGEST_CATCH).find(|&at| self.code(at).is(b'{'));
                let Some(close) = open.and_then(|open| self.close_of(open)) else {
                    return false;
                };
                has_check |= (at..close).any(|at| self.code(at) == word::EXPECT);
                at = close;
            } else if self.code(at).is_word() {
                others.push(at);
            }
            at += 1;
        }
        let may_check = |&at: &usize| self.code(at) == word::THROW || self.is_check(at);
        has_check && !others.iter().any(may_check)
    }

    fn check_expect(&mut self, at: usize) {
        let Some(close) = self.close_of(at + 1) else {
            return;
        };
        let value = at + 2..close;
        if !self.code(close + 1).is(b'.') {
            return;
        }
        let first = self.text(close + 2);
        if matches!(first, b"resolves" | b"rejects") {
            self.check_unawaited(at);
            return;
        }
        let open = close + 3;
        let Some(end) = self.close_of(open).filter(|_| self.code(open).is(b'(')) else {
            return;
        };
        let expected = open + 1..end;
        let is_constant = match first {
            b"toBe" | b"toEqual" | b"toStrictEqual" => self.is_same_literal(&value, &expected),
            b"toBeTruthy" | b"toBeDefined" => self.is_always_true(value),
            b"toBeFalsy" => value.len() == 1 && self.code(value.start) == word::LOWER_FALSE,
            b"toBeGreaterThanOrEqual" => {
                self.is_length(value) && expected.len() == 1 && self.text(expected.start) == b"0"
            }
            _ => false,
        };
        if is_constant {
            self.report_constant(at);
        }
    }

    fn check_unawaited(&mut self, at: usize) {
        let before = self.previous(at);
        let is_statement = before.is_any(b"{};") || (self.starts_line(at) && before.is(b')'));
        if !is_statement {
            return;
        }
        self.report(Rule::EmptyTest, at, UNAWAITED);
    }

    fn check_node_assert(&mut self, at: usize) {
        let is_member = self.code(at + 1).is(b'.');
        let open = at + 1 + 2 * usize::from(is_member);
        if self.previous(at).is(b'.') || !self.code(open).is(b'(') {
            return;
        }
        let Some(close) = self.close_of(open) else {
            return;
        };
        let arguments = self.split(open + 1..close);
        let name = if is_member { self.text(at + 2) } else { b"ok" };
        let is_constant = match (name, arguments.as_slice()) {
            (b"ok" | b"isTrue", [value, ..]) => self.is_always_true(value.clone()),
            (b"equal" | b"strictEqual" | b"deepEqual", [left, right, ..]) => {
                self.is_same_literal(left, right)
            }
            _ => false,
        };
        if is_constant {
            self.report_constant(at);
        }
    }
}
