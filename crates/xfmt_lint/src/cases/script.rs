use crate::code::Code;

use super::{Found, Reader};

const GROUPS: &[&[u8]] = &[b"describe", b"suite", b"xdescribe", b"fdescribe"];
const DEEPEST_GROUP: usize = 32;
const TESTS: &[&[u8]] = &[b"test", b"it", b"xit", b"xtest", b"fit"];
/// What can stand between `test` and its title.
const MODIFIERS: &[&[u8]] = &[
    b"concurrent",
    b"describe",
    b"each",
    b"failing",
    b"fails",
    b"for",
    b"only",
    b"runIf",
    b"sequential",
    b"serial",
    b"skip",
    b"skipIf",
    b"todo",
    b"todoIf",
];

/// A `describe(...)` that the reader is in.
struct Group {
    title: String,
    is_skipped: bool,
    end: usize,
}

/// `test.skip("title", ...)`, taken apart.
struct Call {
    title: std::ops::Range<usize>,
    close: usize,
    is_group: bool,
    is_skipped: bool,
}

impl Reader<'_> {
    pub(super) fn script(&mut self) {
        let mut groups: Vec<Group> = Vec::new();
        let mut at = 0;
        while at < self.tokens.len() {
            while groups.last().is_some_and(|group| group.end <= at) {
                groups.pop();
            }
            let is_start = self.code(at).is_word() && !self.previous(at).is(b'.');
            let Some(call) = is_start.then(|| self.call(at)).flatten() else {
                at += 1;
                continue;
            };
            let title = self.title(call.title.clone());
            let is_skipped = call.is_skipped || groups.iter().any(|group| group.is_skipped);
            if call.is_group && groups.len() < DEEPEST_GROUP {
                at = call.title.end;
                groups.push(Group {
                    title,
                    is_skipped,
                    end: call.close,
                });
                continue;
            }
            let titles = groups.iter().map(|group| group.title.as_str());
            let titles: Vec<_> = titles.chain([title.as_str()]).collect();
            self.found.push(Found {
                name: titles.join(" > "),
                at,
                is_skipped,
                range: at..call.close + 1,
                title: call.title,
            });
            at = call.close + 1;
        }
    }

    fn call(&self, at: usize) -> Option<Call> {
        let first = self.text(at);
        let mut is_group = GROUPS.contains(&first);
        if !is_group && !TESTS.contains(&first) {
            return None;
        }
        let mut is_skipped = matches!(first, b"xdescribe" | b"xit" | b"xtest");
        let mut open = at + 1;
        while self.code(open).is(b'.') {
            let modifier = self.text(open + 1);
            if !MODIFIERS.contains(&modifier) {
                return None;
            }
            is_group |= modifier == b"describe";
            is_skipped |= matches!(modifier, b"skip" | b"todo" | b"failing" | b"fails");
            open += 2;
            if matches!(
                modifier,
                b"each" | b"for" | b"skipIf" | b"runIf" | b"todoIf"
            ) {
                open = match self.code(open) {
                    Code::STRING => open + 1,
                    code if code.is(b'(') => self.close_of(open)? + 1,
                    _ => return None,
                };
            }
        }
        if !self.code(open).is(b'(') {
            return None;
        }
        let close = self.close_of(open)?;
        let mut end = open + 1;
        while end < close && !self.code(end).is(b',') {
            end = if self.code(end).opens() {
                self.close_of(end)? + 1
            } else {
                end + 1
            };
        }
        let has_title = self.code(open + 1).is_string() || (is_group && end < close);
        let has_body = end < close || is_skipped;
        (has_title && has_body).then_some(Call {
            title: open + 1..end,
            close,
            is_group,
            is_skipped,
        })
    }
}
