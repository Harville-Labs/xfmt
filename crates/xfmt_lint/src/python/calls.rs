use memchr::memmem;

use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const UNCLOSED: &str =
    "Nothing closes this file. Use `with open(...) as file:`, or `Path(...).read_text()`.";
const REQUEST: &str = "This blocks the whole event loop until it finishes. Await an async client such as `httpx.AsyncClient`, or call it with `asyncio.to_thread(...)`.";
const TIMEOUT: &str =
    "This waits forever when the server doesn't answer. Pass a `timeout`, such as `timeout=10`.";
const STRIP: &str = "removes any of these characters, not the text as a whole. Use `removeprefix(...)` or `removesuffix(...)`.";
const READS: &[&str] = &["read", "readline", "readlines", "write", "writelines"];
const LOADS: &[&str] = &["load", "safe_load", "reader", "DictReader"];
const DUMPS: &[&str] = &["dump", "safe_dump"];
const FARTHEST_CALL: usize = 64;
const VERBS: &[&str] = &["get", "post", "put", "patch", "delete", "head", "request"];
const RUNS: &[&str] = &["run", "call", "check_call", "check_output"];

impl Analysis<'_> {
    /// Checks an `open(...)` whose file is used at once, so that nothing can close it.
    pub(super) fn check_open(&mut self, index: usize, from: usize) {
        let close = self.brackets.close_of(index + 1);
        let is_read = self.code(close + 1).is(b'.')
            && self.code(close + 3).is(b'(')
            && READS.contains(&self.text(close + 2));
        if is_read || self.is_handed_over(index, close, from) {
            self.report(Rule::UnclosedFile, index, UNCLOSED);
        }
    }

    fn is_handed_over(&self, index: usize, close: usize, from: usize) -> bool {
        if index < from + 4 || !self.code(close + 1).is_any(b"),") {
            return false;
        }
        let is_method = |open: usize, names: &[&str]| {
            open > from + 2 && self.code(open - 2).is(b'.') && names.contains(&self.text(open - 1))
        };
        if self.code(index - 1).is(b'(') {
            return is_method(index - 1, LOADS);
        }
        if !self.code(index - 1).is(b',') {
            return false;
        }
        let first = from.max(index.saturating_sub(FARTHEST_CALL));
        let mut depth = 0usize;
        for at in (first..index).rev() {
            let code = self.code(at);
            if code.closes() {
                depth += 1;
            } else if code.opens() {
                if depth == 0 {
                    return is_method(at, DUMPS);
                }
                depth -= 1;
            }
        }
        false
    }

    /// Checks a call such as `requests.get(...)` in an async function.
    pub(super) fn check_blocking_request(&mut self, index: usize) {
        let member = self.text(index + 2);
        let blocks = match self.text(index) {
            "requests" | "httpx" => VERBS.contains(&member),
            "subprocess" => RUNS.contains(&member),
            _ => false,
        };
        if blocks && self.code(index + 3).is(b'(') {
            self.report(Rule::BlockingRequest, index, REQUEST);
        }
    }

    /// Checks a call such as `requests.get(...)` for the time after which it gives up.
    pub(super) fn check_timeout(&mut self, index: usize) {
        let open = index + 3;
        let is_request = VERBS.contains(&self.text(index + 2)) && self.code(open).is(b'(');
        if !is_request || !self.imports_requests() {
            return;
        }
        let close = self.brackets.close_of(open);
        let sets_timeout = (open + 1..close).any(|at| {
            let is_unpacked = self.code(at).is(b'*') && self.code(at + 1).is(b'*');
            let is_limited = self.code(at) == word::TIMEOUT && self.code(at + 2) != word::NONE;
            is_unpacked || is_limited
        });
        if !sets_timeout && close > open + 1 {
            self.report(Rule::MissingTimeout, index, TIMEOUT);
        }
    }

    fn imports_requests(&mut self) -> bool {
        let source = self.source;
        *self
            .imports_requests
            .get_or_insert_with(|| memmem::find(source, b"import requests").is_some())
    }

    /// Checks `a.lstrip("data:")`, which reads as if it removed a prefix.
    pub(super) fn check_strip(&mut self, index: usize, code: Code) {
        let argument = self.code(index + 2);
        if argument != Code::STRING || !self.code(index + 3).is(b')') {
            return;
        }
        let text = self.text(index + 2);
        let characters = text
            .trim_start_matches(['b', 'B'])
            .trim_matches(['"', '\'']);
        let letters = characters.bytes().filter(u8::is_ascii_alphabetic).count();
        let is_repeated = |(at, byte): (usize, u8)| characters.as_bytes()[..at].contains(&byte);
        let reads_as_text = letters >= 2
            && (3..=32).contains(&characters.len())
            && !characters.contains('\\')
            && (letters < characters.len() || characters.bytes().enumerate().any(is_repeated));
        if reads_as_text {
            let method = match code {
                word::LSTRIP => "lstrip",
                word::RSTRIP => "rstrip",
                _ => "strip",
            };
            self.report(Rule::StripCharacters, index, format!("`{method}` {STRIP}"));
        }
    }
}
