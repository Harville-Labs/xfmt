use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const UNCHECKED: &str = "Nothing notices when this command fails. Pass `check=True`, or `check=False` if a failure is fine.";
const LONGEST_USE: usize = 4096;
/// What a finished process has besides its exit status.
const OUTPUT: &[&str] = &["stdout", "stderr", "args"];

impl Analysis<'_> {
    /// Checks `run(...)` or `call(...)` of `subprocess`. The expression starts at `first`, and the
    /// call at `member`.
    pub(super) fn check_process(&mut self, first: usize, member: usize, from: usize) {
        let open = member + 1;
        let close = self.brackets.close_of(open);
        if self.has_argument(open, "check") {
            return;
        }
        let is_run = self.code(member) == word::RUN;
        let is_whole = first == from && self.ends_statement(close + 1);
        let is_ignored = if is_whole && self.starts_statement(first) {
            true
        } else if is_run && self.code(close + 1).is(b'.') {
            OUTPUT.contains(&self.text(close + 2))
        } else {
            let is_assigned = first > 1
                && self.code(first - 1).is(b'=')
                && self.code(first - 2).is_python_name()
                && self.starts_statement(first - 2);
            is_run
                && is_whole
                && is_assigned
                && self.text(first - 2) != "_"
                && !self.reads_status(first - 2, close + 1)
        };
        if is_ignored {
            self.report(Rule::UncheckedProcess, first, UNCHECKED);
        }
    }

    /// Whether a call has an argument of this name, or unpacks some that can't be seen.
    pub(super) fn has_argument(&self, open: usize, name: &str) -> bool {
        self.parts_of_call(open).iter().any(|argument| {
            let first = argument.start;
            let is_unpacked = self.code(first).is(b'*') && self.code(first + 1).is(b'*');
            is_unpacked || (self.code(first + 1).is(b'=') && self.text(first) == name)
        })
    }

    pub(super) fn starts_statement(&self, index: usize) -> bool {
        let starts_line = self.tokens.get(index).is_some_and(|it| it.starts_line());
        starts_line || (index > 0 && self.code(index - 1).is_any(b";:"))
    }

    fn ends_statement(&self, index: usize) -> bool {
        let code = self.code(index);
        code == Code::NONE || code.is(b';') || self.tokens[index].starts_line()
    }

    /// Whether the code after an assignment may look at how the process ended.
    fn reads_status(&self, name: usize, from: usize) -> bool {
        let indent = self.tokens[name].indent(self.source);
        let function = self.block().around.function;
        let function = function.and_then(|index| self.blocks.get(index));
        let mut depth = 0usize;
        for index in from..self.tokens.len() {
            if index > from + LONGEST_USE {
                return true;
            }
            let token = self.tokens[index];
            let code = token.code();
            let starts_line = depth == 0 && token.starts_line();
            if starts_line
                && function.is_some_and(|it| token.indent(self.source) <= it.header_indent)
            {
                return false;
            }
            depth += usize::from(code.opens());
            depth = depth.saturating_sub(usize::from(code.closes()));
            if code != self.code(name) || self.code(index - 1).is(b'.') {
                continue;
            }
            let next = self.code(index + 1);
            if starts_line && next.is(b'=') && token.indent(self.source) <= indent {
                return false;
            }
            if !next.is(b'.') || !OUTPUT.contains(&self.text(index + 2)) {
                return true;
            }
        }
        false
    }
}
