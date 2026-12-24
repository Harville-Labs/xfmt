use std::ops::Range;

use crate::code::word;

use super::{Found, Reader};

const FARTHEST_NAME: usize = 64;

impl Reader<'_> {
    pub(super) fn go(&mut self) {
        let mut at = 0;
        while at < self.tokens.len() {
            let is_test = self.code(at) == word::FUNC
                && self.starts_line(at)
                && [&b"Test"[..], b"Fuzz"]
                    .iter()
                    .any(|start| self.text(at + 1).starts_with(start));
            let block = is_test.then(|| self.end_of_block(at)).flatten();
            let Some((open, close)) = block else {
                at += 1;
                continue;
            };
            let skips = |at: usize| {
                self.code(at + 1).is(b'.')
                    && matches!(self.text(at + 2), b"Skip" | b"Skipf" | b"SkipNow")
            };
            let is_skipped = self.has_statement(open + 1..close, skips);
            self.push(at, at + 1, close, is_skipped);
            at = close + 1;
        }
    }

    pub(super) fn rust(&mut self) {
        let mut at = 0;
        while at < self.tokens.len() {
            let test = self.rust_test(at);
            let Some((name, close, is_skipped)) = test else {
                at += 1;
                continue;
            };
            self.push(at, name, close, is_skipped);
            at = close + 1;
        }
    }

    /// The name and the end of the test whose first attribute is here, and whether it is ignored.
    fn rust_test(&self, start: usize) -> Option<(usize, usize, bool)> {
        let mut at = start;
        let mut is_test = false;
        let mut is_ignored = false;
        while self.code(at).is(b'#') && self.code(at + 1).is(b'[') {
            let close = self.close_of(at + 1)?;
            let mut end = at + 2;
            while end < close && !self.code(end).is_any(b"(=") {
                end += 1;
            }
            is_test |= matches!(
                self.text(end - 1),
                b"test" | b"rstest" | b"test_case" | b"quickcheck"
            );
            is_ignored |= self.code(at + 2) == word::IGNORE;
            at = close + 1;
        }
        is_test.then_some(())?;
        let keyword = (at..at + FARTHEST_NAME).find(|&at| self.code(at) == word::FN)?;
        let (_, close) = self.end_of_block(keyword)?;
        Some((keyword + 1, close, is_ignored))
    }

    /// Reads XCTest and Swift Testing.
    pub(super) fn swift(&mut self) {
        let mut at = 0;
        let mut marks = None;
        while at < self.tokens.len() {
            if self.code(at).is(b'@') {
                if self.text(at + 1) == b"Test" {
                    marks = Some(at);
                }
                at += 2;
                if self.code(at).is(b'(') {
                    at = self.close_of(at).unwrap_or(at) + 1;
                }
                continue;
            }
            if self.code(at) != word::FUNC {
                if self.code(at).is_any(b"{}") {
                    marks = None;
                }
                at += 1;
                continue;
            }
            let start = marks.take();
            let is_test = start.is_some() || self.text(at + 1).starts_with(b"test");
            let block = is_test.then(|| self.end_of_block(at)).flatten();
            let Some((open, close)) = block else {
                at += 1;
                continue;
            };
            let skips = |at: usize| self.text(at) == b"throw" && self.text(at + 1) == b"XCTSkip";
            let is_disabled =
                |marks: Range<usize>| marks.clone().any(|at| self.text(at) == b"disabled");
            let start = start.unwrap_or(at);
            let is_skipped = is_disabled(start..at) || self.has_statement(open + 1..close, skips);
            self.push(start, at + 1, close, is_skipped);
            at = close + 1;
        }
    }

    fn push(&mut self, start: usize, name: usize, close: usize, is_skipped: bool) {
        self.found.push(Found {
            name: self.name(name),
            at: name,
            is_skipped,
            range: start..close + 1,
            title: name..name + 1,
        });
    }
}
