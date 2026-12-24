//! The same for tests in Rust, Go and Swift.

use std::{ops::Range, path::Path};

use memchr::memmem;

use super::Reader;
use crate::{Rule, code::Code};

pub(crate) const FIXED_WAIT: &str = "This waits a fixed time and hopes that it is enough. Wait until the result is there, with a time limit, or control the clock.";
/// How many statements after a wait may do something before the check.
pub(crate) const STEPS_TO_CHECK: usize = 3;

/// How many tokens the attributes and the name of a test may have.
const LONGEST_HEAD: usize = 32;

/// Parts of names and words that say that a test is about time itself.
const TIMES: &[&str] = &[
    "age",
    "backoff",
    "clock",
    "cooldown",
    "cron",
    "deadline",
    "debounc",
    "delay",
    "duration",
    "elaps",
    "evict",
    "expir",
    "heartbeat",
    "idle",
    "interval",
    "keepalive",
    "latency",
    "lease",
    "mtime",
    "modtime",
    "pause",
    "period",
    "rate",
    "refresh",
    "schedul",
    "sleep",
    "stale",
    "synctest",
    "throttl",
    "tick",
    "time",
    "ttl",
    "wait",
    "watchdog",
    "window",
];
/// The same for the code of a test, where more general words mean little.
const TIMED_CODE: &[&str] = &[
    "after(",
    "backoff",
    "clock",
    "debounc",
    "elaps",
    "evict",
    "expir",
    "instant::now",
    "interval",
    "modtime",
    "mtime",
    "since(",
    "stale",
    "start_paused",
    "synctest",
    "throttl",
    "tick(",
    "ticker",
    "time.now",
    "time::pause",
    "timeout",
    "timer",
    "ttl",
];

/// Starts of words in the title of a test that something stays as it is.
const ABSENCES: &[&str] = &[
    "ignor",
    "keep",
    "leave",
    "neither",
    "never",
    "nothing",
    "once",
    "only",
    "prevent",
    "refus",
    "remain",
    "skip",
    "stay",
    "stop",
    "still",
    "unchanged",
    "without",
];

/// Whether a title says that something doesn't happen, which only a wait can show.
pub(super) fn is_about_absence(title: &str) -> bool {
    let mut words = String::with_capacity(title.len() + 8);
    for letter in title.chars() {
        if letter.is_ascii_uppercase() {
            words.push(' ');
        }
        words.push(letter.to_ascii_lowercase());
    }
    let mut parts = words.split(|letter: char| !letter.is_ascii_alphanumeric());
    words.contains("n't")
        || parts.any(|word| {
            matches!(word, "no" | "not") || ABSENCES.iter().any(|start| word.starts_with(start))
        })
}

/// Whether time has to pass, because a test is about time or about something that never happens.
pub(crate) fn is_about_time(name: &str, body: &str) -> bool {
    let names = |text: &str, parts: &[&str]| {
        let text = text.to_ascii_lowercase();
        let has = |part: &&str| memmem::find(text.as_bytes(), part.as_bytes()).is_some();
        parts.iter().any(has)
    };
    names(name, TIMES) || is_about_absence(name) || names(body, TIMED_CODE)
}

/// Whether a folder or file has a name about tests, such as `testenv` or `tests_and_kats`.
pub(crate) fn names_tests(path: &Path) -> bool {
    let mut parts = path.iter().filter_map(|part| part.to_str());
    parts.any(|part| part.starts_with("test") || part.ends_with("tests") || part.ends_with("_test"))
}

impl Reader<'_> {
    /// Checks a Rust test for `sleep` right before an assertion. Its attributes start at or after
    /// the earliest token.
    pub(super) fn check_waits(&mut self, earliest: usize, body: &Range<usize>) {
        let text = |range: Range<usize>| {
            let (first, last) = (self.tokens.get(range.start), self.tokens.get(range.end - 1));
            let range = first
                .zip(last)
                .map(|(first, last)| first.start()..last.end());
            let text = range.and_then(|range| self.source.get(range));
            std::str::from_utf8(text.unwrap_or_default()).unwrap_or_default()
        };
        if body.is_empty() || memmem::find(text(body.clone()).as_bytes(), b"sleep").is_none() {
            return;
        }
        let start = body.start.saturating_sub(LONGEST_HEAD).max(earliest);
        let head = text(start..body.start);
        if is_about_time(head, text(body.clone())) {
            return;
        }
        let statements = self.statements(body);
        for at in 0..statements.len() {
            let before = at
                .checked_sub(1)
                .map(|before| text(statements[before].clone()));
            if !self.is_sleep(&statements[at]) || before.is_some_and(ends_something) {
                continue;
            }
            let next = statements[at + 1..].iter().take(STEPS_TO_CHECK);
            let first = next
                .map(|next| text(next.clone()))
                .find(|next| !only_reads(next) || synchronizes(next));
            let expects = |check: &str| check.starts_with("assert") && !expects_nothing(check);
            if first.is_some_and(expects) && !lets_clock_move(text(statements[at].clone())) {
                self.report(Rule::FixedWait, statements[at].start, FIXED_WAIT);
            }
        }
    }

    /// Splits a block into its statements.
    fn statements(&self, body: &Range<usize>) -> Vec<Range<usize>> {
        let mut statements = Vec::new();
        let mut start = body.start;
        let mut at = start;
        while at < body.end {
            let code = self.code(at);
            let is_block = code.is(b'{');
            if code.opens() {
                at = self.close_within(at, body.end - at).unwrap_or(body.end);
            }
            let next = self.code(at + 1);
            let goes_on = next.is_any(b".?;,)") || self.text(at + 1) == b"else";
            if code.is(b';') || (is_block && !goes_on) {
                statements.push(start..(at + 1).min(body.end));
                start = at + 1;
            }
            at += 1;
        }
        if start < body.end {
            statements.push(start..body.end);
        }
        statements
    }

    /// Whether this is `thread::sleep(...)` or `sleep(...).await`.
    fn is_sleep(&self, statement: &Range<usize>) -> bool {
        let is_path = |at: &usize| self.code(*at).is_word() || self.code(*at).is(b':');
        let path = statement.clone().take_while(is_path).last();
        path.is_some_and(|last| {
            self.text(last) == b"sleep" && self.code(last + 1) == Code::symbol(b'(')
        })
    }
}

/// Whether a sleep is only long enough for two moments to differ.
fn lets_clock_move(sleep: &str) -> bool {
    let number = sleep.split_once("from_millis(").map(|(_, rest)| rest);
    number.is_some_and(|number| number.as_bytes().get(1) == Some(&b')'))
}

/// Whether a statement ends something, so that the wait behind it shows that nothing more comes.
pub(crate) fn ends_something(statement: &str) -> bool {
    let statement = statement.to_ascii_lowercase();
    ["cancel", "stop("]
        .iter()
        .any(|part| statement.contains(part))
}

/// Whether a statement of a test, between a wait and its check, changes nothing.
pub(crate) fn only_reads(statement: &str) -> bool {
    ["let ", "print", "eprint", "dbg!"]
        .iter()
        .any(|start| statement.starts_with(start))
}

/// Whether a statement waits for the other side itself, so that the sleep only gives it a start.
fn synchronizes(statement: &str) -> bool {
    [".join(", "recv(", ".wait(", ".kill("]
        .iter()
        .any(|part| statement.contains(part))
}

/// Whether an assertion says that nothing has happened, which only time can show.
fn expects_nothing(check: &str) -> bool {
    let has = |part: &str| memmem::find(check.as_bytes(), part.as_bytes()).is_some();
    check.starts_with("assert_err")
        || has("!(!")
        || has("is_none()")
        || has("is_empty()")
        || has("is_err()")
        || has(", 0)")
        || has(", 0,")
}
