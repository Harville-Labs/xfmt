use xfmt_format::swift::{Id, Node};

use super::Check;
use crate::{
    Rule,
    security::{WEAK_HASH, names_credential},
};

impl Check<'_> {
    /// Reports `Insecure.MD5.hash(data: Data(password.utf8))`.
    pub(super) fn check_hashed_secret(&mut self, call: Id) {
        let Some(callee) = self.tree.nodes(call).next() else {
            return;
        };
        let is_weak = matches!(
            self.source_of(callee),
            "Insecure.MD5.hash" | "Insecure.SHA1.hash" | "CC_MD5" | "CC_SHA1"
        );
        if !is_weak || self.place.holds_test_code {
            return;
        }
        let holds_credential = self
            .arguments(call)
            .iter()
            .flat_map(|&argument| self.tokens(argument))
            .any(|token| names_credential(self.word(token).as_bytes()));
        let makes_credential = || {
            let function = self
                .around(call)
                .find(|&id| self.tree.is(id, Node::FunctionDecl));
            function.is_some_and(|function| {
                let mut tokens = self.tokens(function);
                tokens.any(|token| self.word(token) == "func")
                    && tokens
                        .next()
                        .is_some_and(|name| names_credential(self.word(name).as_bytes()))
            })
        };
        if holds_credential || makes_credential() {
            self.report(Rule::WeakHash, call, WEAK_HASH);
        }
    }
}
