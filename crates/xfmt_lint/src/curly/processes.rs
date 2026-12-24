use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const STATUS: &str = "Nobody looks at the exit status, so a command that fails counts as done. Check it: `if !status.success() { bail!(\"git failed: {status}\") }`.";
const OUTPUT: &str = "This reads the output of a command that may have failed. Check `output.status.success()` first, and show `output.stderr` when it isn't.";
const FARTHEST_COMMAND: usize = 1024;
const LONGEST_CHAIN: usize = 64;
const LONGEST_TYPE: usize = 8;
const LONGEST_USE: usize = 2048;

impl Analysis<'_> {
    pub(super) fn check_process(&mut self, index: usize, code: Code) {
        let is_plain = self.is_method_call(index) && self.code(index + 2).is(b')');
        let Some(end) = is_plain.then(|| self.end_of_result(index + 3)).flatten() else {
            return;
        };
        let start = self.start_of_chain(index - 1);
        let is_dropped = self.previous(start).is_any(b";{}");
        let is_kept = code == word::OUTPUT && self.previous(start).is(b'=') && start > 1;
        if !(is_dropped || is_kept) || !self.is_command(start, index) || self.is_test(index) {
            return;
        }
        if is_dropped {
            self.report(Rule::UncheckedProcess, index, STATUS);
        } else if self.only_reads_text(start - 2, end) {
            self.report(Rule::UncheckedProcess, index, OUTPUT);
        }
    }

    /// The `;` after a result whose error is handled, as in `.status().await?;`.
    fn end_of_result(&self, from: usize) -> Option<usize> {
        let mut at = from;
        let mut is_handled = false;
        for _ in 0..LONGEST_CHAIN {
            if self.code(at).is(b'?') {
                is_handled = true;
                at += 1;
            } else if self.code(at).is(b'.') && self.code(at + 1) == word::AWAIT {
                at += 2;
            } else if self.code(at).is(b'.') && !is_handled {
                let method = self.text(at + 1);
                is_handled = matches!(method, "unwrap" | "expect");
                let keeps = is_handled || matches!(method, "context" | "with_context" | "map_err");
                at = self.close_of(at + 2).filter(|_| keeps)? + 1;
            } else {
                break;
            }
        }
        (is_handled && self.code(at).is(b';')).then_some(at)
    }

    /// The first token of `a::b(c).d(e)`, whose last dot is given.
    fn start_of_chain(&self, dot: usize) -> usize {
        let mut at = dot;
        loop {
            let before = self.previous(at);
            let goes_on = before.is_word() && before != word::LET && before != word::RETURN
                || before.is_any(b".:?");
            if before.is_any(b")]") {
                at = self.partner(at - 1).unwrap_or(0);
            } else if goes_on {
                at -= 1;
            } else {
                return at;
            }
        }
    }

    fn is_command(&self, start: usize, end: usize) -> bool {
        let names_command =
            |from: usize, to: usize| (from..to).any(|at| self.text(at) == "Command");
        if names_command(start, end.min(start + LONGEST_TYPE)) {
            return true;
        }
        let name = self.code(start);
        name.is_word()
            && self.code(start + 1).is(b'.')
            && (start.saturating_sub(FARTHEST_COMMAND)..start).any(|at| {
                self.code(at) == name
                    && self.code(at + 1).is_any(b"=:")
                    && names_command(at + 1, at + LONGEST_TYPE)
            })
    }

    /// Whether the rest of the block takes `stdout` from the name and nothing else.
    fn only_reads_text(&self, name: usize, from: usize) -> bool {
        let code = self.code(name);
        let block = self.enclosing().and_then(|open| self.close_of(open));
        let end = block.unwrap_or(from).min(from + LONGEST_USE);
        if !code.is_word() || block.is_some_and(|block| block > end) {
            return false;
        }
        let mark = format!("{{{}", self.text(name));
        let is_shown =
            |at: usize| self.code(at) == Code::STRING && self.text(at).contains(mark.as_str());
        let mut uses = (from..end).filter(|&at| self.code(at) == code && !self.is_member(at));
        let reads = |at: usize| self.code(at + 1).is(b'.') && self.text(at + 2) == "stdout";
        uses.next().is_some_and(reads) && uses.all(reads) && !(from..end).any(is_shown)
    }
}
