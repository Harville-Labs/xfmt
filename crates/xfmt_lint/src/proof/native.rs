use std::ops::Range;

use memchr::memmem;

use crate::code::{Code, word};

use super::Reader;

const LONGEST_HEADER: usize = 64;

impl Reader<'_> {
    pub(super) fn rust(&mut self) {
        for at in memmem::find_iter(self.source, b"assert") {
            if let Some(name) = self.token_at(at) {
                self.check_rust_assert(name + 1);
            }
        }
        self.rust_tests();
    }

    fn rust_tests(&mut self) {
        let mut test_end = 0;
        for at in memmem::find_iter(self.source, b"test") {
            let Some(mark) = self.token_at(at) else {
                continue;
            };
            let is_test = self.code(mark) == word::TEST && self.code(mark + 1).is_any(b"](");
            if let Some((name, body)) = (is_test && mark >= test_end)
                .then(|| self.rust_test(mark))
                .flatten()
            {
                self.check_waits(mark.saturating_sub(2).max(test_end), &body);
                test_end = body.end;
                self.check_body(name, name, body);
            }
        }
    }

    /// The token that starts at this offset.
    fn token_at(&self, offset: usize) -> Option<usize> {
        let at = self.tokens.partition_point(|token| token.start() < offset);
        (self.tokens.get(at)?.start() == offset).then_some(at)
    }

    pub(super) fn cpp(&mut self) {
        for at in 0..self.tokens.len() {
            if self.code(at).is_word() && self.code(at + 1).is(b'(') {
                self.check_cpp(at);
            }
        }
    }

    /// The name and the body of the test function that this attribute marks.
    fn rust_test(&self, mark: usize) -> Option<(usize, Range<usize>)> {
        let mut open = mark;
        while open > 0 && !self.code(open).is(b'[') {
            if !(self.code(open).is_word() || self.code(open).is(b':')) {
                return None;
            }
            open -= 1;
        }
        if !self.previous(open).is(b'#') {
            return None;
        }
        let mut at = self.close_of(open)? + 1;
        let mut name = None;
        for _ in 0..LONGEST_HEADER {
            let code = self.code(at);
            if code == word::FN {
                name = Some(at + 1);
            } else if code.is(b'{') {
                break;
            } else if code.is_any(b"[(") {
                let close = self.close_of(at)?;
                if (at..close).any(|at| self.text(at).starts_with(b"should_")) {
                    return None;
                }
                at = close;
            } else if code == Code::ARROW || code.is_any(b";}") {
                return None;
            }
            at += 1;
        }
        let close = self.close_of_test(at).filter(|_| self.code(at).is(b'{'))?;
        Some((name?, at + 1..close))
    }

    fn check_rust_assert(&mut self, at: usize) {
        let open = at + 1;
        let Some(name) = at.checked_sub(1).map(|name| self.text(name)) else {
            return;
        };
        if !matches!(name, b"assert" | b"assert_eq")
            || !self.code(at).is(b'!')
            || !self.code(open).is(b'(')
            || self.previous(at - 1) == Code::ARROW
        {
            return;
        }
        let Some(close) = self.close_of(open) else {
            return;
        };
        let arguments = self.split(open + 1..close);
        self.check_arguments(at - 1, name == b"assert_eq", &arguments);
    }

    fn check_arguments(&mut self, at: usize, compares: bool, arguments: &[Range<usize>]) {
        let is_constant = match arguments {
            [left, right, ..] if compares => self.is_same_literal(left, right),
            [value, ..] if !compares => self.is_always_true(value.clone()),
            _ => false,
        };
        if is_constant {
            self.report_constant(at);
        }
    }

    fn check_cpp(&mut self, at: usize) {
        let name = self.text(at);
        let compares = matches!(name, b"EXPECT_EQ" | b"ASSERT_EQ");
        let is_assertion = compares
            || matches!(
                name,
                b"EXPECT_TRUE" | b"ASSERT_TRUE" | b"CHECK" | b"REQUIRE"
            );
        if !is_assertion {
            return;
        }
        let Some(close) = self.close_of(at + 1) else {
            return;
        };
        let arguments = self.split(at + 2..close);
        self.check_arguments(at, compares, &arguments);
    }
}
