use xfmt_format::swift::{Id, NONE, Node};

use super::Check;
use crate::Rule;

const DELEGATE: &str = "This keeps its delegate alive, and a delegate usually keeps this, so neither is ever freed. Make it `weak var`.";

impl Check<'_> {
    /// Reports `var delegate: SomeDelegate?` in a class, without `weak`.
    pub(super) fn check_variable(&mut self, id: Id) {
        let is_member = self.tree.parent_is(id, Node::MemberItem);
        if !is_member || self.place.holds_test_code || !self.is_plain_variable(id) {
            return;
        }
        let Some(bindings) = self.tree.child(id, Node::PatternBindingList) else {
            return;
        };
        let &[binding] = self.nodes(bindings).as_slice() else {
            return;
        };
        let name = self.word(self.tree.first(binding));
        let names_protocol = self
            .tree
            .child(binding, Node::TypeAnnotation)
            .and_then(|of| self.tree.child(of, Node::OptionalType))
            .is_some_and(|of| {
                let of = self.source_of(of);
                of.trim_end_matches(['?', ')']).ends_with("Delegate")
            });
        if name == "delegate"
            && names_protocol
            && !self.is_computed(binding)
            && self.is_in_class(id)
        {
            self.report(Rule::RetainCycle, binding, DELEGATE);
        }
    }

    fn is_plain_variable(&self, id: Id) -> bool {
        let has_attribute = self
            .tree
            .child(id, Node::AttributeList)
            .is_some_and(|list| !self.tree.is_empty(list));
        let modifiers = self.tree.child(id, Node::ModifierList);
        let is_special = modifiers.is_some_and(|modifiers| {
            self.tokens(modifiers).any(|token| {
                matches!(
                    self.word(token),
                    "weak" | "unowned" | "static" | "class" | "override"
                )
            })
        });
        !has_attribute && !is_special && self.tree.word(id, "var", self.source) != NONE
    }

    /// Whether a variable has a getter instead of a place in memory.
    fn is_computed(&self, binding: Id) -> bool {
        let Some(block) = self.tree.child(binding, Node::AccessorBlock) else {
            return false;
        };
        let accessors = self.tree.child(block, Node::AccessorList);
        !accessors.is_some_and(|accessors| {
            let mut accessors = self.tree.nodes(accessors);
            accessors.all(|accessor| {
                self.tree
                    .direct_tokens(accessor)
                    .any(|token| matches!(self.word(token), "didSet" | "willSet"))
            })
        })
    }

    fn is_in_class(&self, id: Id) -> bool {
        let of = self
            .around(id)
            .find(|&outer| self.tree.is(outer, Node::TypeDecl));
        of.is_some_and(|of| {
            self.tree
                .direct_tokens(of)
                .any(|token| matches!(self.word(token), "class" | "actor"))
        })
    }
}
