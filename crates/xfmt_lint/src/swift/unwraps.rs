use xfmt_format::swift::{Id, Kind, Node};

use super::Check;
use crate::Rule;

const UNWRAP: &str =
    "`!` crashes when there is no value. Use `guard let`, `if let` or `??`, or throw an error.";
const TRY: &str =
    "`try!` crashes on any error. Use `try` in a `do` or in a function that `throws`.";
const CAST: &str =
    "`as!` crashes when the value has another type. Use `as?`, and say what happens if it fails.";

/// Types of Core Foundation, for which `as?` doesn't compile.
const UNCHECKED_TYPES: &[&str] = &[
    "AXUIElement",
    "AXValue",
    "SecCertificate",
    "SecIdentity",
    "SecKey",
];

impl Check<'_> {
    pub(super) fn check_force_unwrap(&mut self, id: Id) {
        let Some(value) = self.tree.nodes(id).next() else {
            return;
        };
        if self.may_crash(id) && !self.has_fixed_outcome(value) {
            self.report_at(Rule::Unwrap, self.tree.last(id), UNWRAP);
        }
    }

    pub(super) fn check_try(&mut self, id: Id) {
        let Some(value) = self.tree.nodes(id).next_back() else {
            return;
        };
        if self.tree.has_token(id, Kind::Exclamation)
            && self.may_crash(id)
            && !self.has_fixed_outcome(value)
        {
            self.report(Rule::Unwrap, id, TRY);
        }
    }

    pub(super) fn check_cast(&mut self, id: Id) {
        let mark = self.tree.token(id, Kind::Exclamation);
        let mut nodes = self.tree.nodes(id);
        let (Some(value), Some(target)) = (nodes.next(), nodes.last()) else {
            return;
        };
        let is_registered =
            self.tree.is(value, Node::Call) && self.callee(value).starts_with("dequeueReusable");
        let target = self.source_of(target);
        let is_unchecked = target.starts_with("CF")
            || target.starts_with("CG")
            || UNCHECKED_TYPES.contains(&target.trim_end_matches('?'));
        if self.tree.has_token(id, Kind::Exclamation)
            && !is_unchecked
            && !is_registered
            && self.may_crash(id)
        {
            self.report_at(Rule::Unwrap, mark - 1, CAST);
        }
    }

    /// Whether a value comes from text in the source only, so that any run shows if it works.
    fn has_fixed_outcome(&self, value: Id) -> bool {
        if self.tree.is(value, Node::MemberAccess) {
            return self.member(value) == "baseAddress";
        }
        if !self.tree.is(value, Node::Call) {
            return false;
        }
        let encodes = self.callee(value) == "data" && self.source_of(value).ends_with(".utf8)");
        encodes || self.has_fixed_arguments(value)
    }

    /// Whether this is code of a program, and not of a test or a preview.
    fn may_crash(&self, id: Id) -> bool {
        if self.place.holds_test_code {
            return false;
        }
        !self.around(id).any(|outer| match self.tree.kind(outer) {
            Node::MacroExpansion | Node::MacroExpansionDecl => {
                self.source_of(outer).starts_with("#Preview")
            }
            Node::TypeDecl => self
                .tree
                .child(outer, Node::InheritanceClause)
                .is_some_and(|clause| self.source_of(clause).contains("PreviewProvider")),
            _ => false,
        })
    }
}
