use memchr::memmem;

use crate::code::{Code, word};

use super::Reader;

const LONGEST_HEADER: usize = 64;
const LONGEST_TEST: usize = 1 << 20;

impl Reader<'_> {
    pub(super) fn rust(&mut self) {
        for at in memmem::find_iter(self.source, b"assert") {
            if let Some(name) = self.token_at(at) {
                self.check_rust_assert(name + 1);
            }
        }
        let prints = [&b"println!"[..], b"dbg!"];
        if !prints
            .iter()
            .any(|print| memmem::find(self.source, print).is_some())
        {
            return;
        }
        for at in memmem::find_iter(self.source, b"test") {
            let Some(mark) = self.token_at(at) else {
                continue;
            };
            if self.code(mark) == word::TEST && self.code(mark + 1).is_any(b"](") {
                self.check_rust_test(mark);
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

    fn check_arguments(&mut self, at: usize, compares: bool, arguments: &[std::ops::Range<usize>]) {
        let is_constant = match arguments {
            [left, right, ..] if compares => self.is_same_literal(left, right),
            [value, ..] if !compares => self.is_always_true(value.clone()),
            _ => false,
        };
        if is_constant {
            self.report_constant(at);
        }
    }

    fn check_rust_test(&mut self, mark: usize) {
        let mut open = mark;
        while open > 0 && !self.code(open).is(b'[') {
            if !(self.code(open).is_word() || self.code(open).is(b':')) {
                return;
            }
            open -= 1;
        }
        if !self.previous(open).is(b'#') {
            return;
        }
        let Some(mut at) = self.close_of(open).map(|close| close + 1) else {
            return;
        };
        let mut name = None;
        for _ in 0..LONGEST_HEADER {
            let code = self.code(at);
            if code == word::FN {
                name = Some(at + 1);
            } else if code.is(b'{') {
                break;
            } else if code.is_any(b"[(") {
                let Some(close) = self.close_of(at) else {
                    return;
                };
                let has_reason = (at..close).any(|at| self.text(at).starts_with(b"should_"));
                if has_reason {
                    return;
                }
                at = close;
            } else if code == Code::ARROW || code.is_any(b";}") {
                return;
            }
            at += 1;
        }
        let Some(name) = name else {
            return;
        };
        let Some(close) = self.close_within(at, LONGEST_TEST) else {
            return;
        };
        self.check_body(name, at + 1..close);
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
