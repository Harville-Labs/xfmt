use crate::{
    Rule,
    code::{Code, word},
};

use super::{Analysis, names::BindingKind};

const STAR: &str =
    "Import the names you use. `import *` hides where names come from and breaks unused checks.";

impl Analysis<'_> {
    pub(super) fn import(&mut self, from: usize, end: usize) {
        let mut at = from;
        while at < end {
            let first = at;
            while at < end && !self.code(at).is(b',') && self.code(at) != word::AS {
                at += 1;
            }
            if self.code(at) == word::AS && at < end {
                let root = self.code(first);
                let offset = self.tokens[first].start();
                self.names.may_use(root, offset);
                self.bind_alias(at - 1, at + 1, at == first + 1);
                at += 2;
            } else {
                let kind = if at == first + 1 {
                    BindingKind::Import
                } else {
                    BindingKind::Submodule
                };
                self.names
                    .bind(self.code(first), first, kind, self.block_id());
            }
            at += 1;
        }
    }

    pub(super) fn import_from(&mut self, from: usize, end: usize) {
        let is_future = self.code(from) == word::FUTURE;
        let mut at = from;
        while at < end && self.code(at) != word::IMPORT {
            at += 1;
        }
        at += 1;
        while at < end {
            let code = self.code(at);
            if code.is(b'*') {
                self.has_star_import = true;
                self.report(Rule::StarImport, at, STAR);
            } else if self.code(at + 1) == word::AS && !is_future {
                self.bind_alias(at, at + 2, true);
                at += 2;
            } else if code.is_python_name() {
                let kind = if is_future {
                    BindingKind::Other
                } else {
                    BindingKind::Import
                };
                self.names.bind(code, at, kind, self.block_id());
            }
            at += 1;
        }
    }

    fn bind_alias(&mut self, original: usize, alias: usize, is_plain: bool) {
        let code: Code = self.code(alias);
        let kind = if is_plain && self.code(original) == code {
            BindingKind::Reexport
        } else {
            BindingKind::Import
        };
        self.names.bind(code, alias, kind, self.block_id());
    }
}
