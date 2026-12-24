use xfmt_format::swift::{Id, Kind, Node};

use super::Check;
use crate::{Rule, proof};

const SKIPPED: &str = "This test never runs. Fix or delete it, or say why it is disabled.";
const ALWAYS: &str =
    "This is always true, so it checks nothing. Compare the result with the value you expect.";
/// Functions that neither check something nor call code that may.
const PLAIN: &[&str] = &[
    "print",
    "debugPrint",
    "dump",
    "min",
    "max",
    "abs",
    "zip",
    "stride",
];

impl Check<'_> {
    pub(super) fn check_attribute(&mut self, id: Id) {
        if !self.source_of(id).starts_with("@Test") && !self.source_of(id).starts_with("@Suite") {
            return;
        }
        let disabled = self.arguments(id).into_iter().find(|&argument| {
            let text = self.source_of(argument).trim_end_matches([',', ' ']);
            text == ".disabled()"
        });
        if let Some(disabled) = disabled {
            self.report(Rule::SkippedTest, disabled, SKIPPED);
        }
    }

    /// Reports a test that never checks its result.
    pub(super) fn check_test(&mut self, id: Id) {
        let name = self.tree.token(id, Kind::Identifier);
        if !self.is_test(id, self.word(name)) {
            return;
        }
        let Some(body) = self.tree.child(id, Node::CodeBlock) else {
            return;
        };
        let statements = self.statements(body);
        if statements.is_empty() {
            if !self.has_comment(body) {
                self.report_at(Rule::EmptyTest, name, proof::EMPTY);
            }
            return;
        }
        let first = self.inner(statements[0]);
        let skips = first.is_some_and(|first| {
            self.tree.is(first, Node::ThrowStmt) && self.source_of(first).ends_with("XCTSkip()")
        });
        if skips {
            self.report(Rule::SkippedTest, statements[0], SKIPPED);
            return;
        }
        let text = self.source_of(body).as_bytes();
        if !self.may_check(body) && !proof::only_has_to_finish(self.word(name).as_bytes(), text) {
            self.report_at(Rule::MissingAssertion, name, proof::UNCHECKED);
        }
    }

    fn is_test(&self, id: Id, name: &str) -> bool {
        let attributes = self.tree.child(id, Node::AttributeList);
        let is_marked = attributes.is_some_and(|attributes| {
            self.tree
                .nodes(attributes)
                .any(|attribute| self.word(self.tree.first(attribute) + 1) == "Test")
        });
        if is_marked {
            return true;
        }
        let signature = self.tree.child(id, Node::Signature);
        let clause =
            signature.and_then(|signature| self.tree.child(signature, Node::ParameterClause));
        let takes_nothing = clause.is_some_and(|clause| self.tokens(clause).len() == 2);
        name.starts_with("test")
            && takes_nothing
            && self.tree.parent_is(id, Node::MemberItem)
            && self.around(id).any(|outer| {
                self.tree.is(outer, Node::TypeDecl)
                    && self
                        .tree
                        .child(outer, Node::InheritanceClause)
                        .is_some_and(|clause| self.source_of(clause).contains("TestCase"))
            })
    }

    /// Whether a test can fail, or leaves the check to another function.
    fn may_check(&self, body: Id) -> bool {
        let tokens = self.tokens(body);
        tokens.clone().any(|token| {
            let word = self.word(token);
            let next = self.tree.token_kind(token + 1);
            match self.tree.token_kind(token) {
                Some(Kind::Keyword) => {
                    let catches_nothing = matches!(next, Some(Kind::PostfixQuestion));
                    matches!(word, "throw") || (word == "try" && !catches_nothing)
                }
                Some(Kind::Identifier) => {
                    let is_free = self.tree.token_kind(token - 1) != Some(Kind::Period)
                        || self.word(token.saturating_sub(2)) == "self";
                    let is_function = next == Some(Kind::LeftParen)
                        && is_free
                        && word.starts_with(|first: char| first.is_ascii_lowercase());
                    proof::names_check(word.as_bytes())
                        || matches!(word, "measure" | "record")
                        || (is_function && !PLAIN.contains(&word))
                }
                _ => false,
            }
        })
    }

    pub(super) fn check_macro(&mut self, id: Id) {
        let is_check = matches!(self.word(self.tree.first(id) + 1), "expect" | "require");
        if is_check {
            self.check_constant(id, "true");
        }
    }

    pub(super) fn check_assertion(&mut self, call: Id) {
        match self.callee(call) {
            "XCTAssert" | "XCTAssertTrue" => self.check_constant(call, "true"),
            "XCTAssertFalse" => self.check_constant(call, "false"),
            _ => {}
        }
    }

    fn check_constant(&mut self, call: Id, value: &str) {
        let first = self.arguments(call).first().copied();
        if first.is_some_and(|first| self.source_of(first).trim_end_matches([',', ' ']) == value) {
            self.report(Rule::ConstantAssertion, call, ALWAYS);
        }
    }
}
