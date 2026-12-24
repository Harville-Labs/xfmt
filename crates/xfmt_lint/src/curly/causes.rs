use crate::{Rule, code::word};

use super::Analysis;

const LOST: &str = "This drops the error, which says what went wrong. Keep it: `.map_err(|error| ConfigError::Read(error))`, or `.context(\"read config\")` with anyhow.";
const LONGEST_GENERICS: usize = 16;

/// Modules and types whose errors say more than that something failed.
const SOURCES: &[&str] = &[
    "fs",
    "File",
    "serde_json",
    "serde_yaml",
    "toml",
    "reqwest",
    "TcpListener",
    "TcpStream",
    "UnixListener",
    "UnixStream",
];
const METHODS: &[&str] = &[
    "read_to_string",
    "read_to_end",
    "spawn",
    "output",
    "status",
    "wait_with_output",
];

impl Analysis<'_> {
    /// Reports `fs::read(path).map_err(|_| Failed)`. Errors that only say yes or no, such as those
    /// of numbers and slices, are left out.
    pub(super) fn check_replaced_error(&mut self, index: usize) {
        let is_dropped = self.is_method_call(index)
            && self.code(index + 2).is(b'|')
            && self.text(index + 3).starts_with('_')
            && self.code(index + 4).is(b'|');
        if is_dropped && self.says_what_failed(index - 1) && !self.is_test(index) {
            self.report(Rule::LostCause, index, LOST);
        }
    }

    fn says_what_failed(&self, dot: usize) -> bool {
        let mut end = dot;
        if self.previous(end) == word::AWAIT {
            end = end.saturating_sub(2);
        }
        let open = end.checked_sub(1).and_then(|close| self.partner(close));
        let Some(open) = open.filter(|_| self.previous(end).is(b')')) else {
            return false;
        };
        let mut name = open.saturating_sub(1);
        if self.code(name).is(b'>') {
            let first = open.saturating_sub(LONGEST_GENERICS);
            let generics =
                (first..open).rfind(|&at| self.code(at).is(b'<') && self.previous(at).is(b':'));
            name = generics.map_or(name, |generics| generics.saturating_sub(3));
        }
        if self.previous(name).is(b'.') {
            let takes_nothing = open + 2 == end;
            let method = self.text(name);
            return METHODS.contains(&method) && (takes_nothing || method.starts_with("read_to_"));
        }
        self.previous(name).is(b':')
            && name > 2
            && SOURCES.contains(&self.text(name - 3))
            && !self.text(name).starts_with("to_")
    }
}
