use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Reader};

const FIXED: &str = "This waits a fixed time and hopes that it is enough. Wait until the result is there, with a time limit, or control the clock.";
/// The longest wait that only lets other tasks run, in seconds.
const TURN: f64 = 0.005;
const LONGEST_PROMISE: usize = 32;
pub(super) const WAITS: &[&[u8]] = &[b"delay", b"setTimeout", b"sleep", b"waitForTimeout"];
/// Starts of names that wait for something to be over.
const ENDS: &[&str] = &[
    "assert", "done", "end", "expect", "finish", "next", "settle", "until", "wait", "when",
];
/// Starts of words in the title of a test that something stays as it is.
const ABSENCES: &[&str] = &[
    "ignor",
    "keep",
    "never",
    "once",
    "only",
    "prevent",
    "refus",
    "remain",
    "skip",
    "stay",
    "still",
    "unchanged",
    "without",
];
/// Parts of names in a test that is about time.
const CLOCKS: &[&str] = &[
    "time",
    "clock",
    "ttl",
    "expir",
    "debounc",
    "throttl",
    "delay",
    "durat",
    "elaps",
    "interval",
    "latency",
    "sleep",
    "stale",
    "monotonic",
    "perf_counter",
    "freeze",
    "rate",
    "now",
];

impl Reader<'_> {
    /// Checks for a wait of a fixed length that a check follows.
    pub(super) fn check_wait(&mut self, title: usize, body: Range<usize>) {
        if !self.may_wait || self.is_about_absence(title) {
            return;
        }
        let mut is_about_time = None;
        let mut at = body.start;
        while at < body.end {
            if let Some(end) = self.inner_block(at, &body) {
                at = end;
                continue;
            }
            if let Some(end) = self.fixed_wait(at)
                && self.is_checked_next(end, &body)
                && !self.follows_end(at, &body)
                && !self.repeats_check(at, end, &body)
                && !*is_about_time.get_or_insert_with(|| self.is_about_time(title, &body))
            {
                self.report(Rule::FixedWait, at, FIXED);
                return;
            }
            at += 1;
        }
    }

    /// The end of a loop or a function inside the test, if one starts here.
    fn inner_block(&self, at: usize, body: &Range<usize>) -> Option<usize> {
        let code = self.code(at);
        if self.language == Language::Python {
            let starts = self.starts_line(at)
                && (matches!(code, word::WHILE | word::FOR | word::DEF | word::CLASS)
                    || (code == word::ASYNC && matches!(self.code(at + 1), word::DEF | word::FOR)));
            starts.then_some(())?;
            let indent = self.tokens[at].indent(self.source);
            let mut depth = 0usize;
            return (at + 1..body.end)
                .find(|&index| {
                    let is_out = depth == 0
                        && self.starts_line(index)
                        && self.tokens[index].indent(self.source) <= indent;
                    depth += usize::from(self.code(index).opens());
                    depth = depth.saturating_sub(usize::from(self.code(index).closes()));
                    is_out
                })
                .or(Some(body.end));
        }
        let open = match code {
            Code::ARROW | word::DO => at + 1,
            word::WHILE | word::FOR | word::FUNCTION if !self.previous(at).is(b'.') => {
                let open = (at + 1..at + 4).find(|&index| self.code(index).is(b'('))?;
                self.close_of(open)? + 1
            }
            _ => return None,
        };
        if self.code(open).is(b'{') {
            return self.close_of(open);
        }
        let is_loop = matches!(code, word::WHILE | word::FOR);
        is_loop.then(|| (open..body.end).find(|&index| self.code(index).is(b';')))?
    }

    /// The end of a statement that starts here and only waits.
    fn fixed_wait(&self, at: usize) -> Option<usize> {
        if self.language == Language::Python {
            if !self.starts_line(at) {
                return None;
            }
            let call = at + usize::from(self.code(at) == word::AWAIT);
            let is_module = matches!(self.text(call), b"time" | b"asyncio" | b"anyio" | b"trio");
            let sleep = call + 2 * usize::from(is_module);
            let open = sleep + 1;
            let is_wait = self.code(sleep) == word::SLEEP
                && self.code(open).is(b'(')
                && self.is_long(open + 1..self.close_of(open)?, 1.0);
            return is_wait.then(|| self.close_of(open).map(|close| close + 1))?;
        }
        if self.code(at) != word::AWAIT {
            return None;
        }
        let end = if self.code(at + 1) == word::NEW && self.code(at + 2) == word::PROMISE {
            self.waiting_promise(at + 3)?
        } else {
            let mut callee = at + 1;
            while self.code(callee + 1).is(b'.') {
                callee += 2;
            }
            let open = callee + 1;
            let waits = WAITS.contains(&self.text(callee));
            let close = self.close_of(open)?;
            (waits && self.code(open).is(b'(') && self.is_long(open + 1..close, 1000.0))
                .then_some(close)?
        };
        Some(end + 1 + usize::from(self.code(end + 1).is(b';')))
    }

    /// The end of `new Promise((done) => setTimeout(done, 500))`, from after `Promise` on.
    fn waiting_promise(&self, from: usize) -> Option<usize> {
        let open = (from..from + 5).find(|&index| self.code(index).is(b'('))?;
        let close = self.close_of(open)?;
        if close > open + LONGEST_PROMISE {
            return None;
        }
        let mut words = (open + 1..close).filter(|&index| self.code(index).is_word());
        let resolve = self.code(words.next()?);
        let timer = words.find(|&index| self.code(index) != resolve)?;
        if self.text(timer) != b"setTimeout" || !self.code(timer + 1).is(b'(') {
            return None;
        }
        let timer_close = self.close_of(timer + 1)?;
        let arguments = self.split(timer + 2..timer_close);
        let [callback, length] = arguments.as_slice() else {
            return None;
        };
        let only_resolves = callback
            .clone()
            .all(|index| !self.code(index).is_word() || self.code(index) == resolve);
        (only_resolves && self.is_long(length.clone(), 1000.0)).then_some(close)
    }

    /// Whether these tokens are a number, or a constant, that makes a wait of some length.
    fn is_long(&self, length: Range<usize>, per_second: f64) -> bool {
        if length.len() != 1 {
            return false;
        }
        let text = String::from_utf8_lossy(self.text(length.start)).replace('_', "");
        if self.code(length.start) == Code::NUMBER {
            return text
                .parse()
                .is_ok_and(|length: f64| length / per_second > TURN);
        }
        !text.is_empty() && !text.bytes().any(|byte| byte.is_ascii_lowercase())
    }

    /// Whether the test checks something right after the wait, and not that nothing happened.
    fn is_checked_next(&self, wait_end: usize, body: &Range<usize>) -> bool {
        let is_check =
            |at: usize| self.code(at) == word::EXPECT || self.text(at).starts_with(b"assert");
        let mut lines = 0;
        let mut at = wait_end;
        while at < body.end && !is_check(at) {
            at += 1;
            lines += usize::from(self.starts_line(at));
            if lines > 1 {
                return false;
            }
        }
        let end = (at + 1..body.end)
            .find(|&index| self.starts_line(index) || self.code(index).is(b';'))
            .unwrap_or(body.end);
        let expects_nothing = (at..end).any(|index| self.is_about_nothing(index));
        at < body.end && !expects_nothing
    }

    /// Whether a part of a check says that something isn't there.
    fn is_about_nothing(&self, index: usize) -> bool {
        let is_empty_list = self.code(index).is(b'[') && self.code(index + 1).is(b']');
        let is_empty = matches!(
            self.text(index),
            b"0" | b"false" | b"False" | b"None" | b"null" | b"undefined"
        );
        let name = self.text(index);
        is_empty_list
            || is_empty
            || self.code(index) == word::NOT
            || name.starts_with(b"assertNot")
            || matches!(
                name,
                b"assert_not_called"
                    | b"assertFalse"
                    | b"assertIsNone"
                    | b"toBeNull"
                    | b"toBeUndefined"
                    | b"toBeFalsy"
            )
    }

    /// Whether the line above already waits for the end or checks the result, so that this wait is
    /// there to see that nothing more happens.
    fn follows_end(&self, wait: usize, body: &Range<usize>) -> bool {
        let indent = self.tokens[wait].indent(self.source);
        let start = (body.start..wait).rev().find(|&at| {
            self.starts_line(at)
                && self.tokens[at].indent(self.source) <= indent
                && !self.code(at).closes()
                && !self.code(at).is(b'.')
                && !self.code(at).is(b'>')
        });
        start.is_some_and(|start| {
            (start..wait).any(|at| {
                let name = String::from_utf8_lossy(self.text(at)).to_ascii_lowercase();
                self.code(at).is_word()
                    && self.code(at + 1).is(b'(')
                    && ENDS.iter().any(|end| name.starts_with(end))
            }) || self.is_compared_later(start, wait, body)
        })
    }

    /// Whether the test already made the check that follows the wait, so that nothing may change.
    fn repeats_check(&self, wait: usize, check: usize, body: &Range<usize>) -> bool {
        let end = (check + 1..body.end)
            .find(|&index| self.starts_line(index) || self.code(index).is(b';'))
            .unwrap_or(body.end)
            .min(check + LONGEST_PROMISE);
        (body.start..wait)
            .any(|at| (check..end).all(|index| self.text(index) == self.text(at + index - check)))
    }

    /// Whether the line above notes a value that the check after the wait compares with.
    fn is_compared_later(&self, line: usize, wait: usize, body: &Range<usize>) -> bool {
        let name = line + usize::from(self.language == Language::Script);
        self.code(name + 1).is(b'=')
            && (wait..body.end.min(wait + LONGEST_PROMISE * 2))
                .any(|at| self.code(at) == self.code(name) && !self.code(at + 1).is(b'.'))
    }

    /// Whether the title says that something doesn't happen, which only a wait can show.
    fn is_about_absence(&self, title: usize) -> bool {
        let title = String::from_utf8_lossy(self.text(title)).to_ascii_lowercase();
        let mut words = title.split(|letter: char| !letter.is_ascii_alphanumeric());
        title.contains("n't")
            || words.any(|word| {
                matches!(word, "no" | "not") || ABSENCES.iter().any(|start| word.starts_with(start))
            })
    }

    /// Whether the title or the rest of the body says that the test is about time.
    fn is_about_time(&self, title: usize, body: &Range<usize>) -> bool {
        let names_clock = |index: usize| {
            let name = String::from_utf8_lossy(self.text(index)).to_ascii_lowercase();
            CLOCKS.iter().any(|part| name.contains(part))
        };
        let only_waits = |index: usize| {
            WAITS.contains(&self.text(index))
                || (self.code(index + 1).is(b'.') && self.code(index + 2) == word::SLEEP)
        };
        names_clock(title)
            || body
                .clone()
                .any(|index| self.code(index).is_word() && !only_waits(index) && names_clock(index))
    }
}
