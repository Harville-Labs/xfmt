use xfmt_format::swift::{Id, Node};

use super::Check;
use crate::{
    Rule,
    proof::{
        FIXED_WAIT, STEPS_TO_CHECK, SWITCHED_OFF, TEST_ONLY, ends_something, is_about_time,
        only_reads,
    },
};

/// Names by which code finds out that it runs in a test.
const TEST_MARKS: &[&str] = &[
    "\"XCTestConfigurationFilePath\"",
    "\"XCTestBundlePath\"",
    "\"XCTestSessionIdentifier\"",
];

impl Check<'_> {
    pub(super) fn check_text(&mut self, id: Id) {
        let text = self.source_of(id);
        let before = self.source[..self.start(self.tree.first(id))].trim_end();
        let finds_class = matches!(text, "\"XCTest\"" | "\"XCTestCase\"")
            && before.ends_with("NSClassFromString(");
        if (finds_class || TEST_MARKS.contains(&text)) && !self.place.holds_test_code {
            self.report(Rule::TestOnlyBranch, id, TEST_ONLY);
        }
    }

    pub(super) fn check_switched_off(&mut self, id: Id, conditions: Id) {
        if self.source_of(conditions) == "false" && !self.place.holds_test_code {
            self.report(Rule::ConstantCondition, id, SWITCHED_OFF);
        }
    }

    /// Reports `#if false`.
    pub(super) fn check_disabled_section(&mut self, id: Id) {
        let first = self.tree.first(id);
        let condition = self.tree.nodes(id).next();
        let is_off = condition.is_some_and(|condition| self.source_of(condition) == "false");
        if is_off && self.source_of(id).starts_with("#if") {
            self.report_at(Rule::ConstantCondition, first, SWITCHED_OFF);
        }
    }

    /// Reports `Task.sleep` in a test right before a check.
    pub(super) fn check_fixed_wait(&mut self, item: Id) {
        if !self.place.holds_test_code || !is_sleep(self.source_of(item)) {
            return;
        }
        let Some(list) = self.tree.parent(item) else {
            return;
        };
        let before = self
            .tree
            .nodes(list)
            .take_while(|&other| other != item)
            .last();
        if before.is_some_and(|before| ends_something(self.source_of(before))) {
            return;
        }
        let next = self.tree.nodes(list).skip_while(|&other| other != item);
        let checks = next
            .skip(1)
            .take(STEPS_TO_CHECK)
            .map(|next| self.source_of(next))
            .find(|next| !only_reads(next));
        let checks =
            checks.filter(|next| next.starts_with("XCTAssert") || next.starts_with("#expect"));
        if checks.is_none_or(expects_nothing) {
            return;
        }
        let function = self
            .around(item)
            .find(|&outer| self.tree.is(outer, Node::FunctionDecl));
        let Some(function) = function else {
            return;
        };
        let in_loop = self
            .around(item)
            .take_while(|&outer| outer != function)
            .any(|outer| {
                matches!(
                    self.tree.kind(outer),
                    Node::ForStmt | Node::WhileStmt | Node::RepeatStmt
                )
            });
        let source = self.source_of(function);
        let name = source
            .split_once("func ")
            .and_then(|(_, rest)| rest.split('(').next());
        if !in_loop && !is_about_time(name.unwrap_or_default(), source) {
            self.report(Rule::FixedWait, item, FIXED_WAIT);
        }
    }
}

fn is_sleep(statement: &str) -> bool {
    let call = statement.strip_prefix("try").unwrap_or(statement);
    let call = call.trim_start_matches(['?', '!', ' ']);
    let call = call.strip_prefix("await ").unwrap_or(call);
    ["Task.sleep(", "Thread.sleep(", "sleep(", "usleep("]
        .iter()
        .any(|sleep| call.starts_with(sleep))
}

/// Whether an assertion says that nothing has happened, which only time can show.
fn expects_nothing(check: &str) -> bool {
    [
        "XCTAssertNil",
        "XCTAssertFalse",
        "#expect(!",
        "isEmpty",
        "== nil",
        "== 0",
        ", 0)",
        ", 0,",
        "== false",
    ]
    .iter()
    .any(|part| check.contains(part))
}
