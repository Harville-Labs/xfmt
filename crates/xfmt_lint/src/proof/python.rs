use std::{ops::Range, path::Path};

use crate::code::word;

use super::Reader;

const LONGEST_HEADER: usize = 32;
const FARTHEST_DECORATOR: usize = 64;

impl Reader<'_> {
    pub(super) fn python(&mut self, path: &Path) {
        let stem = path.file_stem().and_then(|stem| stem.to_str());
        let is_collected =
            stem.is_some_and(|stem| stem.starts_with("test") || stem.ends_with("_test"));
        let mut class_indent = None;
        let mut test_end = 0;
        let mut at = 0;
        while at < self.tokens.len() {
            let token = self.tokens[at];
            if token.code() == word::ASSERT {
                self.check_python_assert(at);
            } else if token.code().is_word() && self.code(at + 1).is(b'(') {
                self.check_assert_call(at);
            }
            if !token.starts_line() || !is_collected {
                at += 1;
                continue;
            }
            let indent = token.indent(self.source);
            if class_indent.is_some_and(|class| indent <= class) {
                class_indent = None;
            }
            if token.code() == word::CLASS && indent == 0 {
                class_indent = self.is_test_class(at).then_some(indent);
            }
            let keyword = at + usize::from(token.code() == word::ASYNC);
            if self.code(keyword) == word::DEF {
                let is_reachable = indent == 0 || class_indent.is_some();
                if is_reachable && at >= test_end && self.text(keyword + 1).starts_with(b"test") {
                    let body = self.python_body(keyword, indent);
                    test_end = body.end;
                    self.check_python_test(at, keyword + 1, body);
                }
            }
            at += 1;
        }
    }

    /// Whether a test in this class can't be there to replace one that it inherits.
    fn is_test_class(&self, class: usize) -> bool {
        let bases: Vec<&[u8]> = (class + 2..class + LONGEST_HEADER)
            .take_while(|&at| !self.code(at).is(b':'))
            .filter(|&at| self.code(at).is_word() || self.code(at).is(b','))
            .map(|at| self.text(at))
            .collect();
        let is_case = !bases.contains(&&b","[..])
            && bases.last().is_some_and(|base| base.ends_with(b"TestCase"));
        is_case || (bases.is_empty() && self.text(class + 1).starts_with(b"Test"))
    }

    /// The statements of the function whose name follows a `def`.
    fn python_body(&self, keyword: usize, indent: usize) -> Range<usize> {
        let mut at = keyword + 2;
        let mut depth = 0usize;
        while at < self.tokens.len() {
            let code = self.code(at);
            depth += usize::from(code.opens());
            depth = depth.saturating_sub(usize::from(code.closes()));
            at += 1;
            if depth == 0 && code.is(b':') {
                break;
            }
        }
        let start = at;
        while at < self.tokens.len() {
            let token = self.tokens[at];
            if depth == 0 && token.starts_line() && token.indent(self.source) <= indent {
                break;
            }
            depth += usize::from(token.code().opens());
            depth = depth.saturating_sub(usize::from(token.code().closes()));
            at += 1;
        }
        start..at
    }

    fn check_python_test(&mut self, start: usize, name: usize, body: Range<usize>) {
        self.check_wait(name, body.clone());
        if self.is_empty(&body) || !self.may_check(body.clone()) {
            let is_exempt = self.decorators(start).any(|at| {
                let name = self.text(at);
                matches!(name, b"fixture" | b"skip" | b"xfail")
                    || (self.code(at).is_word()
                        && self.is_check(at)
                        && !matches!(name, b"pytest" | b"unittest"))
            });
            if !is_exempt && !self.leaves_check(name, &body) {
                self.check_body(name, name, body);
            }
        }
    }

    /// Whether the test returns a value for its decorator, or calls a function it was given.
    fn leaves_check(&self, name: usize, body: &Range<usize>) -> bool {
        let parameters = name + 2..self.close_of(name + 1).unwrap_or(name + 2);
        body.clone().any(|at| {
            let code = self.code(at);
            let is_call = self.code(at + 1).is(b'(') && !self.previous(at).is(b'.');
            let returns_value = code == word::RETURN && !self.starts_line(at + 1);
            returns_value || (is_call && parameters.clone().any(|own| self.code(own) == code))
        })
    }

    /// The tokens of the decorators above a function.
    fn decorators(&self, start: usize) -> Range<usize> {
        let mut first = start;
        let mut depth = 0usize;
        for at in (start.saturating_sub(FARTHEST_DECORATOR)..start).rev() {
            depth += usize::from(self.code(at).closes());
            depth = depth.saturating_sub(usize::from(self.code(at).opens()));
            if depth == 0 && self.starts_line(at) {
                if !self.code(at).is(b'@') {
                    break;
                }
                first = at;
            }
        }
        first..start
    }

    fn check_python_assert(&mut self, at: usize) {
        let mut end = at + 1;
        let mut depth = 0usize;
        while end < self.tokens.len() && (depth > 0 || !self.tokens[end].starts_line()) {
            let code = self.code(end);
            if depth == 0 && code.is_any(b",;") {
                break;
            }
            depth += usize::from(code.opens());
            depth = depth.saturating_sub(usize::from(code.closes()));
            end += 1;
        }
        if self.is_always_true(at + 1..end) {
            self.report_constant(at);
        }
    }

    fn check_assert_call(&mut self, at: usize) {
        if !self.text(at).starts_with(b"assert") {
            return;
        }
        let Some(close) = self.close_of(at + 1) else {
            return;
        };
        let arguments = self.split(at + 2..close);
        let is_constant = match (self.text(at), arguments.as_slice()) {
            (b"assertTrue", [value, ..]) => self.is_always_true(value.clone()),
            (b"assertFalse", [value, ..]) => {
                value.len() == 1 && self.code(value.start) == word::FALSE
            }
            (b"assertEqual", [left, right, ..]) => self.is_same_literal(left, right),
            _ => false,
        };
        if is_constant {
            self.report_constant(at);
        }
    }
}
