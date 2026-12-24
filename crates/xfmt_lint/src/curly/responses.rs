use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const UNCHECKED: &str = "`fetch` also succeeds when the server answers with an error, so this reads the error page as data. Check `response.ok` first.";
const FARTHEST_USE: usize = 1024;
/// Methods that read what the server sent.
const READERS: &[&str] = &["json", "text", "blob", "arrayBuffer", "bytes", "formData"];
/// Members that say how the request went.
const ANSWERS: &[&str] = &["ok", "status", "statusText", "type", "redirected"];
/// Parts of the names of addresses that hold the data themselves.
const LOCAL: &[&str] = &["dataurl", "datauri", "bloburl", "objecturl"];

impl Analysis<'_> {
    /// Checks `await (await fetch(url)).json()` and the like.
    pub(super) fn check_response(&mut self, index: usize, code: Code) {
        if code != word::FETCH || !self.code(index + 1).is(b'(') {
            return;
        }
        let Some(close) = self.close_of(index + 1) else {
            return;
        };
        let is_unchecked = if self.code(close + 1).is(b')') {
            self.reads(close + 1)
        } else if self.code(close + 1).is(b'.') && self.text(close + 2) == "then" {
            self.is_read_in_callback(close + 3)
        } else {
            self.assigned_response(index)
                .is_some_and(|name| self.is_read_unchecked(name, close + 1..self.end_of_block()))
        };
        if is_unchecked && !self.is_local(index + 2..close) && !self.is_test(index) {
            self.report(Rule::UncheckedResponse, index, UNCHECKED);
        }
    }

    /// Whether the value that ends here is read, as in `response.json()`.
    fn reads(&self, end: usize) -> bool {
        self.code(end + 1).is(b'.')
            && READERS.contains(&self.text(end + 2))
            && self.code(end + 3).is(b'(')
    }

    /// The variable in `response = await fetch(...)`.
    fn assigned_response(&self, index: usize) -> Option<Code> {
        let start = self.start_of_name(index);
        let is_awaited = self.previous(start) == word::AWAIT;
        self.assigned_name(start.checked_sub(1).filter(|_| is_awaited)?)
    }

    /// Where a name such as `child_process.spawn` starts.
    pub(super) fn start_of_name(&self, index: usize) -> usize {
        let mut start = index;
        while self.is_member(start) && start > 1 {
            start -= 2;
        }
        start
    }

    /// The variable that gets the value that starts here.
    pub(super) fn assigned_name(&self, value: usize) -> Option<Code> {
        if !self.previous(value).is(b'=') {
            return None;
        }
        let mut name = value.checked_sub(2)?;
        if self.previous(name).is(b':') {
            name = name.checked_sub(2)?;
        }
        let is_plain = self.code(name).is_word() && !self.is_member(name);
        is_plain.then(|| self.code(name))
    }

    pub(super) fn end_of_block(&self) -> usize {
        let block = self.enclosing().and_then(|open| self.close_of(open));
        block.unwrap_or(self.tokens.len())
    }

    /// Checks `.then((response) => response.json())`.
    fn is_read_in_callback(&self, open: usize) -> bool {
        let Some(close) = self.close_of(open) else {
            return false;
        };
        let name = open + 1 + usize::from(self.code(open + 1).is(b'('));
        let has_arrow = (name + 1..name + 5).any(|at| self.code(at) == Code::ARROW);
        let is_callback = self.code(name).is_word() && has_arrow;
        let body = name + 1..close;
        is_callback && self.is_read_unchecked(self.code(name), body)
    }

    /// Whether the code reads a response without a look at how the request went. Code that gets the
    /// whole response may look, and SvelteKit's `deserialize` finds the status in the text.
    fn is_read_unchecked(&self, name: Code, code: Range<usize>) -> bool {
        let mut is_read = false;
        for at in code.take(FARTHEST_USE) {
            if self.text(at) == "deserialize" {
                return false;
            }
            let is_dropped =
                self.previous(at) == word::AWAIT && at > 1 && self.code(at - 2).is_any(b";{}");
            if self.code(at) != name || self.is_member(at) || is_dropped {
                continue;
            }
            let is_handed_on = !self.code(at + 1).is(b'.');
            if is_handed_on || ANSWERS.contains(&self.text(at + 2)) {
                return false;
            }
            is_read |= self.reads(at);
        }
        is_read
    }

    /// Whether the address is that of data in memory, or of a file of the program itself.
    fn is_local(&self, arguments: Range<usize>) -> bool {
        let first = self.text(arguments.start);
        let is_data = ["data:", "blob:"]
            .iter()
            .any(|scheme| first[first.len().min(1)..].starts_with(scheme));
        is_data
            || arguments.take(FARTHEST_USE).any(|at| {
                let name = self.text(at).to_ascii_lowercase();
                name == "meta" || LOCAL.iter().any(|part| name.ends_with(part))
            })
    }
}
