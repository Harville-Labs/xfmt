use std::ops::Range;

use crate::code::{Code, word};

use super::{Found, Reader};

/// A class whose body may still go on.
struct Class {
    indent: usize,
    name: String,
    is_skipped: bool,
}

impl Reader<'_> {
    pub(super) fn python(&mut self) {
        let mut classes: Vec<Class> = Vec::new();
        let mut marks: Option<usize> = None;
        let mut is_whole_skipped = false;
        let mut at = 0;
        while at < self.tokens.len() {
            if !self.starts_line(at) {
                at += 1;
                continue;
            }
            let indent = self.tokens[at].indent(self.source);
            classes.retain(|class| class.indent < indent);
            let code = self.code(at);
            if code.is(b'@') {
                marks.get_or_insert(at);
                at = self.end_of_line(at);
                continue;
            }
            let start = marks.take().unwrap_or(at);
            let keyword = at + usize::from(code == word::ASYNC);
            let name = keyword + 1;
            if code == word::CLASS {
                classes.push(Class {
                    indent,
                    name: self.name(name),
                    is_skipped: self.are_skipping(start..at),
                });
                at = self.end_of_line(at);
            } else if self.code(keyword) == word::DEF && self.text(name).starts_with(b"test") {
                let end = self.end_of_indented(keyword, indent);
                let groups = classes.iter().map(|class| class.name.as_str());
                let own = self.name(name);
                let names: Vec<_> = groups.chain([own.as_str()]).collect();
                let is_skipped = classes.iter().any(|class| class.is_skipped)
                    || self.are_skipping(start..at)
                    || self.skips_itself(name, end);
                self.found.push(Found {
                    name: names.join("."),
                    at: name,
                    is_skipped,
                    range: start..end,
                    title: name..name + 1,
                });
                at = end;
            } else {
                let end = self.end_of_line(at);
                is_whole_skipped |=
                    self.text(at) == b"pytestmark" && self.are_skipping(at + 1..end);
                at = end;
            }
        }
        for found in &mut self.found {
            found.is_skipped |= is_whole_skipped;
        }
    }

    /// The end of the block below a line, which is where a line is indented as little again.
    fn end_of_indented(&self, header: usize, indent: usize) -> usize {
        let mut at = self.end_of_line(header);
        while at < self.tokens.len() && self.tokens[at].indent(self.source) > indent {
            at = self.end_of_line(at);
        }
        at
    }

    /// Whether marks such as `@pytest.mark.skip` turn a test off without a condition.
    fn are_skipping(&self, marks: Range<usize>) -> bool {
        marks.clone().any(|at| match self.text(at) {
            b"skip" => self.previous(at).is(b'.') || self.previous(at).is(b'@'),
            b"expectedFailure" => true,
            b"xfail" => {
                let first = at + 2;
                let has_condition = self.code(at + 1).is(b'(')
                    && !self.code(first).is(b')')
                    && self.code(first) != Code::STRING
                    && !self.code(first + 1).is(b'=');
                !has_condition
            }
            _ => false,
        })
    }

    /// Whether the first level of a test has `pytest.skip(...)` or `self.skipTest(...)`.
    fn skips_itself(&self, name: usize, end: usize) -> bool {
        let body = self.end_of_line(name);
        let Some(indent) = self.tokens.get(body).map(|token| token.indent(self.source)) else {
            return false;
        };
        (body..end).any(|at| {
            let is_call = matches!(
                (self.text(at), self.text(at + 2)),
                (b"pytest", b"skip" | b"xfail") | (b"self", b"skipTest")
            );
            is_call && self.starts_line(at) && self.tokens[at].indent(self.source) == indent
        })
    }
}
