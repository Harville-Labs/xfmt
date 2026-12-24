use xfmt_format::swift::{Id, Node};

use super::Check;
use crate::Rule;

const DEBUG: &str = "This prints for debugging. Delete it, or use `Logger`.";
const PLACEHOLDER: &str =
    "This isn't implemented, but the code calls it as if it were. Write it, or remove the caller.";
const FIRST: &str =
    "Use `.first(where:)`, which stops at the first match, instead of `.filter { ... }.first`.";
const LAST: &str =
    "Use `.last(where:)`, which stops at the last match, instead of `.filter { ... }.last`.";
const CONTAINS: &str = "Use `.contains(where:)`, which stops at the first match, instead of `.filter { ... }.isEmpty`.";
const ENVIRONMENT: &str = "Read environment variables in one place, such as `Configuration.swift`, and pass the values on.";

impl Check<'_> {
    pub(super) fn check_call(&mut self, id: Id) {
        self.check_assertion(id);
        self.check_process(id);
        self.check_hashed_secret(id);
        let Some(callee) = self.tree.nodes(id).next() else {
            return;
        };
        match self.source_of(callee) {
            "debugPrint" | "dump" if self.is_left_over(id) => {
                self.report(Rule::Debug, id, DEBUG);
            }
            "fatalError" | "preconditionFailure" if self.is_unwritten(id) => {
                self.report(Rule::Placeholder, id, PLACEHOLDER);
            }
            "getenv" if !self.place.owns_environment => {
                self.report(Rule::ScatteredEnvironment, id, ENVIRONMENT);
            }
            _ => {}
        }
    }

    pub(super) fn check_member(&mut self, id: Id) {
        let Some(base) = self.tree.nodes(id).next() else {
            return;
        };
        let name = self.member(id);
        if name == "environment"
            && !self.place.owns_environment
            && matches!(
                self.source_of(base),
                "ProcessInfo.processInfo" | "ProcessInfo().processInfo"
            )
        {
            self.report(Rule::ScatteredEnvironment, id, ENVIRONMENT);
            return;
        }
        let message = match name {
            "first" => FIRST,
            "last" => LAST,
            "isEmpty" => CONTAINS,
            _ => return,
        };
        let is_called = self.tree.parent(id).is_some_and(|parent| {
            self.tree.is(parent, Node::Call) && self.tree.nodes(parent).next() == Some(id)
        });
        if !is_called && !self.place.holds_test_code && self.is_filter(base) {
            self.report_at(Rule::FilterNext, self.tree.last(id), message);
        }
    }

    /// Whether this is `a.filter { ... }` or `a.filter(\.b)`, which reads all of `a`.
    fn is_filter(&self, call: Id) -> bool {
        if !self.tree.is(call, Node::Call) || self.callee(call) != "filter" {
            return false;
        }
        let takes_path = self
            .arguments(call)
            .iter()
            .any(|&argument| self.tree.child(argument, Node::KeyPath).is_some());
        let callee = self.tree.nodes(call).next();
        let is_lazy = callee.is_some_and(|callee| self.source_of(callee).ends_with(".lazy.filter"));
        !is_lazy && (takes_path || self.last_closure(call).is_some())
    }

    /// Whether a call prints to the console, in code that has no reason to.
    fn is_left_over(&self, call: Id) -> bool {
        let writes_elsewhere = self
            .arguments(call)
            .iter()
            .any(|&argument| self.word(self.tree.first(argument)) == "to");
        !self.place.prints_output
            && !writes_elsewhere
            && self.tree.parent_is(call, Node::CodeBlockItem)
    }

    fn is_unwritten(&self, call: Id) -> bool {
        let Some(&argument) = self.arguments(call).first() else {
            return false;
        };
        let text = self
            .source_of(argument)
            .trim_matches('"')
            .to_ascii_lowercase();
        let says_so = ["not implemented", "not yet implemented", "todo"];
        let is_open =
            text == "unimplemented" || says_so.iter().any(|start| text.starts_with(start));
        is_open && !self.place.holds_test_code
    }
}
