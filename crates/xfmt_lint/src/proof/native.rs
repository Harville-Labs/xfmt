use memchr::memmem;

use crate::code::Code;

use super::Reader;

impl Reader<'_> {
    pub(super) fn rust(&mut self) {
        for at in memmem::find_iter(self.source, b"assert") {
            if let Some(name) = self.token_at(at) {
                self.check_rust_assert(name + 1);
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
