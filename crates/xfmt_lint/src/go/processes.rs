use xfmt_format::go::Id;

use super::Check;
use crate::Rule;

const UNCHECKED: &str = "Nobody looks at the error, so a command that fails counts as done. Check it: `if err := cmd.Run(); err != nil { return err }`. If it really doesn't matter, write `_ =` before it.";

impl Check<'_> {
    /// Reports `cmd.Run()` on a line of its own.
    pub(super) fn check_process(&mut self, id: Id) {
        let Some(call) = self.call(id).filter(|_| !self.place.holds_test_code) else {
            return;
        };
        let (Some(target), "Run" | "Wait" | "Start") = (call.target, call.name) else {
            return;
        };
        let made = self
            .name(target)
            .and_then(|name| self.values.get(name).copied())
            .unwrap_or(target);
        let is_command = self.call(made).is_some_and(|made| {
            made.package == "os/exec" && matches!(made.name, "Command" | "CommandContext")
        });
        let is_stopped = call.name == "Wait" && {
            let source = self.function_source;
            *self.kills.get_or_init(|| source.contains(".Kill()"))
        };
        if is_command && !is_stopped {
            self.report(Rule::UncheckedProcess, id, UNCHECKED);
        }
    }
}
