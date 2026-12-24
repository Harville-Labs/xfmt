use memchr::memmem;
use xfmt_format::go::{Id, Kind, Node};

use super::{Call, Check, Step, errors::names_error};
use crate::{
    Rule,
    proof::{FIXED_WAIT, STEPS_TO_CHECK, SWITCHED_OFF, TEST_ONLY, ends_something, is_about_time},
};

/// Parts of the names of functions that check that something has not happened.
const ABSENCES: &[&str] = &["Empty", "False", "Nil", "Never", "NotC", "Zero"];

/// Parts of a statement that waits for the other side itself.
const SYNCHRONIZES: &[&str] = &["<-", ".Read(", ".Accept(", ".Wait(", ".Recv(", "io.Copy("];

impl Check<'_> {
    pub(super) fn check_switched_off(&mut self, id: Id, condition: Id) {
        if self.name(condition) == Some("false") && !self.place.holds_test_code {
            self.report(Rule::ConstantCondition, id, SWITCHED_OFF);
        }
    }

    /// Reports `testing.Testing()` and `flag.Lookup("test.v")` in code that isn't a test.
    pub(super) fn check_test_branch(&mut self, id: Id, call: &Call) {
        let asks = match (call.package, call.name) {
            ("testing", "Testing") => true,
            ("flag", "Lookup") => call.arguments.first().is_some_and(|&name| {
                self.string(name)
                    .is_some_and(|name| name.starts_with("test."))
            }),
            _ => false,
        };
        if asks && !self.place.holds_test_code && !self.names_tests {
            self.report(Rule::TestOnlyBranch, id, TEST_ONLY);
        }
    }

    /// Reports `time.Sleep` right before a check. The `rest` is this statement and those after it.
    pub(super) fn check_fixed_wait(&mut self, step: Step, before: Option<Id>, rest: &[Id]) {
        let Some((&first, rest)) = rest.split_first().filter(|_| self.is_test_file) else {
            return;
        };
        let Node::Expression(value) = self.tree().node(first) else {
            return;
        };
        let is_sleep = self
            .call(value)
            .is_some_and(|call| call.is("time", "Sleep"));
        if !is_sleep
            || step.in_loop
            || before.is_some_and(|before| ends_something(self.source_of(before)))
        {
            return;
        }
        let mut next = rest.iter().take(STEPS_TO_CHECK);
        let checks = next
            .find_map(|&next| self.expects_something(next))
            .unwrap_or(false);
        if checks && !is_about_time(self.function, self.function_source) {
            self.report(Rule::FixedWait, first, FIXED_WAIT);
        }
    }

    /// Whether a statement checks that something has happened. It returns nothing for one that
    /// only reads a value or checks an error, so that the next statement may tell.
    fn expects_something(&self, statement: Id) -> Option<bool> {
        let source = self.source_of(statement).as_bytes();
        let has = |part: &&str| memmem::find(source, part.as_bytes()).is_some();
        match self.tree().node(statement) {
            Node::Assign { .. } => SYNCHRONIZES.iter().any(&has).then_some(false),
            Node::If {
                condition,
                setup: None,
                ..
            } if self.is_error_check(condition) => None,
            Node::If { condition, .. } => {
                let fails = [".Fatal", ".Error", ".Fail"].iter().any(has);
                let checks_error =
                    memmem::find(self.source_of(condition).as_bytes(), b"err").is_some();
                Some(fails && !checks_error && !self.means_too_much(condition))
            }
            Node::Expression(value) => {
                let call = self.call(value)?;
                let target = call.target.and_then(|target| self.name(target));
                if !matches!(target, Some("assert" | "require")) {
                    return Some(false);
                }
                if matches!(call.name, "NoError" | "NoErrorf") {
                    return None;
                }
                let is_absence = ABSENCES.iter().any(|part| call.name.contains(part));
                let is_zero = call.arguments.iter().any(|&value| {
                    self.tree().node(value) == Node::Literal && self.source_of(value) == "0"
                });
                Some(!is_absence && !is_zero)
            }
            _ => Some(false),
        }
    }

    /// Whether a condition, which makes a test fail, says that something has happened. Examples
    /// are `called`, `len(calls) > 0` and `result != nil`.
    fn means_too_much(&self, condition: Id) -> bool {
        match self.tree().node(condition) {
            Node::Binary {
                left,
                operator,
                right,
                ..
            } => {
                let is_nothing = matches!(self.source_of(right), "0" | "nil" | "false" | "\"\"");
                let is_error = self.name(left).is_some_and(names_error);
                let exceeds = matches!(self.kind(operator), Kind::NotEqual | Kind::Greater);
                exceeds && is_nothing && !is_error
            }
            Node::Unary { .. } => false,
            _ => true,
        }
    }
}
