use xfmt_format::go::{Id, Node};

use super::Check;
use crate::Rule;

const COPIED: &str = "This gets a copy of a lock, which protects nothing. Take a pointer instead.";

impl Check<'_> {
    /// Reports receivers and parameters that copy a lock.
    pub(super) fn check_copied_locks(&mut self, receiver: Option<Id>, signature: Id) {
        let Node::Signature { parameters, .. } = self.tree().node(signature) else {
            return;
        };
        for list in receiver.into_iter().chain([parameters]) {
            let Node::Parameters { fields, .. } = self.tree().node(list) else {
                continue;
            };
            for &field in self.items(fields) {
                let Node::Field { of, .. } = self.tree().node(field) else {
                    continue;
                };
                if self.names.is_lock(of) || self.names.holds_lock(of) {
                    self.report(Rule::CopiedLock, field, COPIED);
                }
            }
        }
    }
}
