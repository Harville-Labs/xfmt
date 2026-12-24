use xfmt_format::go::{Id, Kind};

use super::{Call, Check};
use crate::{
    Rule,
    security::{WEAK_HASH, names_credential},
};

const SIGNATURE: &str = "Two documents can have the same SHA-1 or MD5 hash, so this signature can be moved to another one. Sign a SHA-256 hash.";
const WEAK: &[&str] = &["crypto/md5", "crypto/sha1"];

impl Check<'_> {
    pub(super) fn check_hashed_secret(&mut self, id: Id, call: &Call) {
        if self.place.holds_test_code {
            return;
        }
        let hashes = match call.name {
            "Sum" => WEAK.contains(&call.package),
            "Write" if call.package.is_empty() => {
                call.target.is_some_and(|target| self.is_weak_hash(target))
            }
            "WriteString" if call.package == "io" => call
                .arguments
                .first()
                .is_some_and(|&target| self.is_weak_hash(target)),
            "SignPKCS1v15" | "SignPSS" if call.package == "crypto/rsa" => {
                let is_weak = call
                    .arguments
                    .iter()
                    .any(|&value| matches!(self.source_of(value), "crypto.SHA1" | "crypto.MD5"));
                if is_weak {
                    self.report(Rule::WeakHash, id, SIGNATURE);
                }
                return;
            }
            _ => return,
        };
        let is_credential = || {
            names_credential(self.function.as_bytes())
                || call
                    .arguments
                    .iter()
                    .any(|&value| self.names_credential(value))
        };
        if hashes && is_credential() {
            self.report(Rule::WeakHash, id, WEAK_HASH);
        }
    }

    /// Whether this name was set to `md5.New()` or `sha1.New()`.
    fn is_weak_hash(&self, target: Id) -> bool {
        self.name(target)
            .and_then(|name| self.values.get(name))
            .and_then(|&made| self.call(made))
            .is_some_and(|made| made.name == "New" && WEAK.contains(&made.package))
    }

    fn names_credential(&self, value: Id) -> bool {
        let (first, last) = (
            self.tree().first(value).index(),
            self.tree().last(value).index(),
        );
        self.file.tokens()[first..=last].iter().any(|token| {
            let text = &self.source[token.start as usize..token.end as usize];
            token.kind == Kind::Name && names_credential(text.as_bytes())
        })
    }
}
