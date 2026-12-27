use xfmt_format::luau::{Id, Kind, Node};

use super::Check;
use crate::{Rule, interner::WordSet};

impl<'a> Check<'a> {
    pub(super) fn check_keys(&mut self, table: Id) {
        let mut keys = WordSet::default();
        for &field in self.tree.children(table) {
            let Some(key) = self.key(field) else {
                continue;
            };
            if !keys.insert(key) {
                let message = format!(
                    "`{key}` is set twice in this table, and only the last one counts. Delete one, or fix the name."
                );
                self.report(Rule::DuplicateKey, field, message);
            }
        }
    }

    /// The key of a field that is written out as a name or a text.
    fn key(&self, field: Id) -> Option<&'a str> {
        match self.tree.kind(field) {
            Node::NamedField => Some(self.word(self.tree.tokens_of(field).start)),
            Node::KeyedField => self.string(self.tree.children(field)[0]),
            _ => None,
        }
    }

    pub(super) fn check_cast(&mut self, cast: Id) {
        let Some(&target) = self.tree.children(cast).last() else {
            return;
        };
        let tokens = self.tree.tokens_of(target);
        let is_any = tokens.len() == 1
            && self.kind_of(tokens.start) == Kind::Name
            && self.word(tokens.start) == "any";
        if is_any {
            let message = "Use the real type. `any` turns off every check on this value. For outside data, cast to `unknown` and test it with `type` or `typeof`.";
            self.report_at(Rule::UntypedEscape, tokens.start, message);
        }
    }
}
