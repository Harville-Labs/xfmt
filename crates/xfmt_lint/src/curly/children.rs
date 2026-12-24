use std::ops::Range;

use memchr::memmem;

use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const SYNC: &str = "This doesn't throw when the program fails, so the script goes on as if it had worked. Check `result.status`, or use `execFileSync(...)`, which throws.";
const ASYNC: &str = "Nothing notices when this program fails. Look at the code in `child.on(\"close\", (code) => ...)`, or use `execFile` with `promisify`, which throws.";
const FARTHEST_USE: usize = 1024;
/// Members of a result that say how the program ended.
const RESULTS: &[&str] = &["status", "error", "signal", "exitCode", "success"];
/// Members of a running program that tell its end, or say that nobody waits for it.
const ENDS: &[&str] = &[
    "exitCode",
    "exited",
    "signalCode",
    "unref",
    "kill",
    "status",
];
/// Names under which files import `child_process`.
const MODULES: &[&str] = &["child_process", "childProcess", "cp", "default"];
/// Programs that fail when there is nothing left to do.
const STOPPERS: &[&str] = &["taskkill", "kill", "pkill", "killall"];
const EVENTS: &[&str] = &["close", "exit"];

impl Analysis<'_> {
    /// Checks `spawnSync(...)` and `spawn(...)` from Node.js or Bun.
    pub(super) fn check_child(&mut self, index: usize, code: Code) {
        let is_sync = code == word::SPAWN_SYNC;
        if !(is_sync || code == word::SPAWN) || !self.code(index + 1).is(b'(') {
            return;
        }
        let Some(close) = self.close_of(index + 1) else {
            return;
        };
        let start = self.start_of_name(index);
        let command = self.text(index + 2).trim_matches(['"', '\'', '`']);
        let program = command.split(' ').next().unwrap_or(command);
        if STOPPERS.contains(&program) {
            return;
        }
        let is_unchecked = if is_sync {
            self.drops_result(start, close)
        } else {
            self.drops_child(start, close)
        };
        if is_unchecked && self.starts_programs(index) && !self.is_test(index) {
            let message = if is_sync { SYNC } else { ASYNC };
            self.report(Rule::UncheckedProcess, index, message);
        }
    }

    /// Whether the function comes from Node.js or Bun and not from the file itself.
    fn starts_programs(&self, index: usize) -> bool {
        let owner = index.checked_sub(2).filter(|_| self.is_member(index));
        let owner = owner.map(|owner| self.text(owner));
        let (is_node, is_bun) = *self.state.starts_programs.get_or_init(|| {
            let imports = |module: &[u8]| memmem::find(self.input.source, module).is_some();
            (imports(b"child_process"), imports(b"from \"bun\""))
        });
        match owner {
            Some("Bun") => true,
            Some(owner) => is_node && MODULES.contains(&owner),
            None => is_node || is_bun,
        }
    }

    fn is_statement(&self, start: usize, close: usize) -> bool {
        let before = self.previous(start);
        let is_first = start == 0 || before.is_any(b";{}") || before == word::AWAIT;
        let is_whole = self.code(close + 1).is_any(b";}") || self.starts_line(close + 1);
        is_first && is_whole && !self.code(close + 1).is(b'.')
    }

    fn drops_result(&self, start: usize, close: usize) -> bool {
        if self.is_statement(start, close) {
            return true;
        }
        if self.code(close + 1).is(b'.') {
            let has_other = self.code(close + 3).is_any(b"|?");
            return matches!(self.text(close + 2), "stdout" | "stderr") && !has_other;
        }
        if self.previous(start).is(b'=') && self.code(start.saturating_sub(2)).is(b'}') {
            let open = self.partner(start - 2).unwrap_or(start);
            return !(open..start)
                .any(|at| RESULTS.contains(&self.text(at)) || self.code(at).is(b'.'));
        }
        let uses = close + 1..self.end_of_block();
        self.declared_name(start)
            .is_some_and(|name| !self.looks_at(name, uses, RESULTS))
    }

    fn drops_child(&self, start: usize, close: usize) -> bool {
        let is_detached = (start..close).any(|at| self.text(at) == "detached");
        if is_detached {
            return false;
        }
        if self.is_statement(start, close) {
            return true;
        }
        let uses = close + 1..self.end_of_block();
        self.declared_name(start)
            .is_some_and(|name| !self.looks_at(name, uses, ENDS))
    }

    /// The variable that gets the value that starts here, if this is all of its scope.
    fn declared_name(&self, value: usize) -> Option<Code> {
        let keyword = self.code(value.checked_sub(3)?);
        let is_declared = matches!(keyword, word::CONST | word::LET | word::VAR);
        self.assigned_name(value).filter(|_| is_declared)
    }

    /// Whether the code reads one of these members, waits for the end, or hands the value on to
    /// code that may do so.
    fn looks_at(&self, name: Code, code: Range<usize>, members: &[&str]) -> bool {
        code.take(FARTHEST_USE).any(|at| {
            if self.code(at) != name || self.is_member(at) {
                return false;
            }
            let member = at + 2 + usize::from(self.code(at + 1).is(b'?'));
            let is_whole = !self.code(member - 1).is(b'.');
            let event = self.text(member + 2).trim_matches(['"', '\'']);
            is_whole || members.contains(&self.text(member)) || EVENTS.contains(&event)
        })
    }
}
