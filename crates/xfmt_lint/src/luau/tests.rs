use xfmt_format::luau::{Id, Node};

use super::Check;
use crate::{Rule, proof};

const SKIPPED: &str = "Fix this test and run it, or delete it.";
const FOCUSED: &str = "Remove the focus so the whole suite runs.";
const GROUPS: &[&str] = &["it", "test", "describe"];

impl Check<'_> {
    pub(super) fn check_test(&mut self, chain: Id) {
        let children = self.tree.children(chain);
        let start = self.tree.tokens_of(chain).start;
        let (Some(&base), Some(&call)) = (children.first(), children.last()) else {
            return;
        };
        if !self.tree.is(base, Node::Name) || !self.tree.is(call, Node::Call) {
            return;
        }
        let arguments = self.arguments(call);
        let is_named = arguments
            .first()
            .is_some_and(|&name| self.tree.is(name, Node::Literal));
        let name = self.word(start);
        let switch = match children.len() {
            2 => name,
            3 if GROUPS.contains(&name) && is_named => {
                self.word(self.tree.tokens_of(children[1]).end - 1)
            }
            _ => return,
        };
        let message = match switch {
            "itSKIP" | "describeSKIP" | "skip" => SKIPPED,
            "xit" | "xdescribe" | "SKIP" if self.is_test => SKIPPED,
            "itFOCUS" | "describeFOCUS" | "only" => FOCUSED,
            "fit" | "fdescribe" | "FOCUS" if self.is_test => FOCUSED,
            _ => return self.check_empty_test(name, start, arguments),
        };
        if children.len() == 3 || is_named || arguments.is_empty() {
            self.report_at(Rule::SkippedTest, start, message);
        }
    }

    fn check_empty_test(&mut self, name: &str, start: u32, arguments: &[Id]) {
        let &[text, function] = arguments else {
            return;
        };
        let is_case = self.is_test && matches!(name, "it" | "test");
        if !is_case || !self.tree.is(text, Node::Literal) || !self.tree.is(function, Node::Closure)
        {
            return;
        }
        let body = self.tree.children(function).last();
        let block = body.and_then(|&body| self.tree.child(body, Node::Block));
        let is_empty = block.is_some_and(|block| self.tree.children(block).is_empty());
        if is_empty && !self.has_comment(self.tree.tokens_of(function)) {
            self.report_at(Rule::EmptyTest, start, proof::EMPTY);
        }
    }
}
