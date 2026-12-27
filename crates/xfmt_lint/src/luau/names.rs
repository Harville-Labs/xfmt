use std::collections::HashSet;

use xfmt_format::luau::{Dialect, Id, Node};

use super::{
    Check,
    globals::is_known,
    scopes::{Declared, Variable},
};
use crate::{Rule, interner::WordSet};

/// Functions that replace the names a file can use, so that nobody can tell which those are.
const ENVIRONMENTS: &[&str] = &["getfenv", "setfenv"];

impl Check<'_> {
    pub(super) fn check_names(&mut self, settings: &HashSet<String>) {
        self.check_unused();
        if self.dialect == Dialect::Luau {
            self.check_globals(settings);
        }
    }

    fn check_unused(&mut self) {
        let variables = std::mem::take(&mut self.names.variables);
        let mut used_after = None;
        for variable in variables.iter().rev() {
            if variable.is_read {
                used_after = Some(variable.statement);
                continue;
            }
            let name = self.word(variable.token);
            let has_later_use = used_after == Some(variable.statement);
            if has_later_use || name.starts_with('_') || !self.is_only_local(variable) {
                continue;
            }
            let advice = match (variable.declared, variable.is_set) {
                (Declared::Function, _) => "is never used. Delete it.",
                (_, true) => "is assigned but never read. Delete it, or use it if you meant to.",
                _ => "is never used. Delete it, or keep only the call if that does something.",
            };
            let message = format!("`{name}` {advice}");
            self.report_at(Rule::UnusedVariable, variable.token, message);
        }
        self.names.variables = variables;
    }

    /// Whether only this file can use a variable, and it does nothing on its own.
    fn is_only_local(&self, variable: &Variable) -> bool {
        let start = self.tree.tokens_of(variable.statement).start;
        variable.declared != Declared::Given
            && self.word(start) != "export"
            && !self.is_closed_later(variable.statement)
            && !self.hides_global(variable)
    }

    /// Whether this is `local game = nil`, which keeps a file from using a name of the platform.
    fn hides_global(&self, variable: &Variable) -> bool {
        let last = self.tree.tokens_of(variable.statement).end - 1;
        self.word(last) == "nil" && is_known(self.word(variable.token), false)
    }

    /// Whether a statement has an attribute such as `<close>`, which uses the value at the end.
    fn is_closed_later(&self, statement: Id) -> bool {
        let list = self.tree.children(statement)[0];
        let mut tokens = self.tree.tokens_of(list);
        self.dialect == Dialect::Lua
            && self.tree.is(list, Node::Bindings)
            && tokens.any(|token| self.word(token) == "close")
    }

    fn check_globals(&mut self, settings: &HashSet<String>) {
        let globals = std::mem::take(&mut self.names.globals);
        let word = |token: u32| self.word(token);
        let mut own = WordSet::default();
        let mut replaces_environment = false;
        for global in &globals {
            let name = word(global.token);
            replaces_environment |= ENVIRONMENTS.contains(&name);
            if global.is_set {
                own.insert(name);
            }
        }
        let mut reported = WordSet::default();
        for global in &globals {
            let name = self.word(global.token);
            let is_fine = replaces_environment
                || name == "_"
                || is_known(name, self.is_test)
                || settings.contains(name)
                || (!global.is_set && own.contains(name));
            if is_fine || !reported.insert(name) {
                continue;
            }
            if global.is_set {
                let message = format!(
                    "`{name}` isn't declared, so this makes a global that every script can change. Write `local` where it starts."
                );
                self.report_at(Rule::ImplicitGlobal, global.token, message);
            } else {
                let message = format!(
                    "`{name}` is not defined. Require it, declare it, or fix the spelling. If the program gets it from outside, list it in `globals` in `.luaurc`."
                );
                self.report_at(Rule::UndefinedName, global.token, message);
            }
        }
        self.names.globals = globals;
    }
}
