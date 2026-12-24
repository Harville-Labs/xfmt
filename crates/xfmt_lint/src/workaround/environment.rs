use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Reader};

const TEST_ONLY: &str = "This makes the code act differently in a test, so no test covers what users run. Pass in what has to differ, such as a client or a setting.";
/// Variables that only a test runner sets.
const RUNNERS: &[&[u8]] = &[
    b"PYTEST_CURRENT_TEST",
    b"VITEST",
    b"VITEST_WORKER_ID",
    b"VITEST_POOL_ID",
    b"JEST_WORKER_ID",
];
/// Files and folders with these names plug into a tool, which can be a test runner.
const TOOLS: &[&str] = &["babel", "jest", "playwright", "vite", "vitest"];
const TEST_MODULES: &[&[u8]] = &[b"pytest", b"unittest", b"_pytest"];

impl Reader<'_> {
    /// Checks for code that asks whether it runs in a test.
    pub(super) fn check_environment(&mut self) {
        if self.language == Language::Script && self.sets_up_tools() {
            return;
        }
        let mut line = usize::MAX;
        for index in 0..self.tokens.len() {
            if self.starts_line(index) {
                line = index;
            }
            let asks = match self.language {
                Language::Python => {
                    self.code(index) == Code::STRING
                        && (self.asks_for_runner(index) || self.asks_for_module(index))
                }
                Language::Script => {
                    self.text(index) == b"env" && self.is_member(index) && self.asks_for_mode(index)
                }
            };
            let is_new = self.findings.last().is_none_or(|last| {
                last.rule != Rule::TestOnlyBranch
                    || last.offset < self.tokens[line.min(index)].start()
            });
            if asks && is_new {
                self.report(Rule::TestOnlyBranch, index, TEST_ONLY);
            }
        }
    }

    /// Whether the file is for a tool such as a test runner or a bundler.
    fn sets_up_tools(&self) -> bool {
        let mut parts = self.path.iter().filter_map(|part| part.to_str());
        parts.any(|part| {
            let stem = part.split('.').next().unwrap_or_default();
            part.contains(".config.") || TOOLS.contains(&stem)
        })
    }

    /// `os.environ.get("PYTEST_CURRENT_TEST")`, or the same with `in`, `[...]` or `getenv`.
    fn asks_for_runner(&self, index: usize) -> bool {
        if !RUNNERS.contains(&self.quoted(index)) {
            return false;
        }
        let is_looked_for = self.code(index + 1) == word::IN
            || (self.is_not(index + 1) && self.code(index + 2) == word::IN);
        let is_read = index > 1
            && ((self.code(index - 1).is(b'(')
                && matches!(self.text(index - 2), b"get" | b"getenv"))
                || (self.code(index - 1).is(b'[')
                    && self.text(index - 2) == b"environ"
                    && !self.code(index + 2).is(b'=')));
        is_looked_for || is_read
    }

    /// `"pytest" in sys.modules`.
    fn asks_for_module(&self, index: usize) -> bool {
        let operator = index + 1 + usize::from(self.is_not(index + 1));
        TEST_MODULES.contains(&self.quoted(index))
            && self.reads(operator, &["in", "sys", ".", "modules"])
    }

    /// `process.env.NODE_ENV === "test"`, `import.meta.env.TEST` and the like, from `env` on.
    fn asks_for_mode(&self, env: usize) -> bool {
        let mut at = env + 1;
        at += usize::from(self.code(at).is(b'?'));
        let (name, end) = if self.code(at).is(b'.') {
            (self.text(at + 1), at + 2)
        } else if self.code(at).is(b'[') && self.code(at + 2).is(b']') {
            (self.quoted(at + 1), at + 3)
        } else {
            return false;
        };
        let is_meta = env > 1 && self.text(env - 2) == b"meta";
        if RUNNERS.contains(&name) || (is_meta && name == b"TEST") {
            return !self.code(end).is(b'=');
        }
        if name != b"NODE_ENV" && !(is_meta && name == b"MODE") {
            return false;
        }
        let compares = |index: usize| {
            matches!(
                self.code(index),
                Code::EQUAL | Code::NOT_EQUAL | Code::STRICT_EQUAL | Code::STRICT_NOT_EQUAL
            )
        };
        let start = env - 2 - 2 * usize::from(is_meta);
        let is_first = compares(end) && self.quoted(end + 1) == b"test";
        let is_second = start > 1 && compares(start - 1) && self.quoted(start - 2) == b"test";
        is_first || is_second
    }
}
