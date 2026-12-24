use xfmt_format::go::{Id, Kind, List, Node};

use super::{Check, calls::RANDOM};
use crate::{Rule, security::names_credential};

impl Check<'_> {
    /// Reports `token := rand.Int()` with the `rand` of `math/rand`.
    pub(super) fn check_random_value(&mut self, left: List, right: List) {
        let (&[left], &[right]) = (self.items(left), self.items(right)) else {
            return;
        };
        if self.place.holds_test_code
            || !self
                .set_name(left)
                .is_some_and(|name| names_credential(name.as_bytes()))
            || names_credential(self.function.as_bytes())
        {
            return;
        }
        let (first, last) = (
            self.tree().first(right).index(),
            self.tree().last(right).index(),
        );
        let is_predictable = self.file.tokens()[first..=last].windows(2).any(|pair| {
            let name = &self.source[pair[0].start as usize..pair[0].end as usize];
            pair[0].kind == Kind::Name
                && pair[1].kind == Kind::Dot
                && matches!(self.names.package(name), Some("math/rand" | "math/rand/v2"))
        });
        if is_predictable {
            self.report(Rule::WeakRandom, right, RANDOM);
        }
    }

    /// The name of what is set in `token = ...`, `user.Token = ...` or `token[i] = ...`.
    fn set_name(&self, target: Id) -> Option<&str> {
        match self.tree().node(target) {
            Node::Selector { name, .. } => Some(self.text(name)),
            Node::Index { target, .. } => match self.tree().node(target) {
                Node::Selector { name, .. } => Some(self.text(name)),
                _ => self.name(target),
            },
            _ => self.name(target),
        }
    }
}
