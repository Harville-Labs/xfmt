use xfmt_format::swift::{Id, Node};

use super::Check;
use crate::Rule;

const UNCHECKED: &str = "Nobody looks at the exit status, so a command that fails counts as done. Check it: `guard process.terminationStatus == 0 else { throw ... }`.";

impl Check<'_> {
    /// Reports `process.waitUntilExit()` in a function that made the `Process` and never asks how
    /// it ended.
    pub(super) fn check_process(&mut self, call: Id) {
        if self.callee(call) != "waitUntilExit" || self.place.holds_test_code {
            return;
        }
        let is_function =
            |&id: &Id| matches!(self.tree.kind(id), Node::FunctionDecl | Node::InitDecl);
        let function = self.around(call).filter(is_function).last();
        let Some(around) = function.or_else(|| self.around(call).last()) else {
            return;
        };
        let known = self.waits.filter(|&(known, _)| known == around);
        let (_, is_ignored) = known.unwrap_or_else(|| {
            let text = self.source_of(around);
            let is_ignored = text.contains("Process()") && !text.contains("termination");
            (around, is_ignored)
        });
        self.waits = Some((around, is_ignored));
        if is_ignored {
            self.report(Rule::UncheckedProcess, call, UNCHECKED);
        }
    }
}
