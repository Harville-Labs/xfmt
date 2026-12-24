use std::ops::Range;

use memchr::memmem;

use crate::{
    Finding, Rule,
    code::{Code, word},
};

use super::{Language, Scan, names_credential};

pub(crate) const WEAK_HASH: &str = "MD5 and SHA-1 are fast and broken, so an attacker can find the secret behind this hash. Use Argon2 or bcrypt for a password, and SHA-256 for a random token.";
const FARTHEST_UPDATE: usize = 256;

/// Drops the findings about SHA-1 in a file that asks Have I Been Pwned about a password, which
/// takes the start of such a hash.
pub(crate) fn allow_breach_checks(source: &[u8], findings: &mut Vec<Finding>) {
    let is_weak = |finding: &Finding| finding.rule == Rule::WeakHash;
    if findings.iter().any(is_weak) && memmem::find(source, b"pwnedpasswords").is_some() {
        findings.retain(|finding| !is_weak(finding));
    }
}

impl Scan<'_> {
    pub(super) fn check_hash(&mut self, index: usize, code: Code) {
        let hashed = match (self.language, code) {
            (
                Language::C,
                word::MD5_C
                | word::SHA1_C
                | word::MD5_UPDATE
                | word::SHA1_UPDATE
                | word::COMMON_MD5
                | word::COMMON_SHA1,
            ) if self.is_called(index) => self.call_after(index + 1),
            (Language::Rust, word::MD5_RUST | word::SHA1_RUST | word::MD5_MODULE) => {
                self.hashed_in_rust(index)
            }
            _ => None,
        };
        let Some(hashed) = hashed else {
            return;
        };
        let is_credential = self.holds_credential(hashed) || self.is_for_credential(index);
        if is_credential {
            self.report(Rule::WeakHash, index, WEAK_HASH);
        }
    }

    fn holds_credential(&self, tokens: Range<usize>) -> bool {
        tokens
            .into_iter()
            .any(|at| self.code(at).is_word() && names_credential(self.text(at)))
    }

    fn call_after(&self, open: usize) -> Option<Range<usize>> {
        if !self.code(open).is(b'(') {
            return None;
        }
        Some(open + 1..self.close_of(open)?)
    }

    /// The arguments of `Md5::digest(...)`, or of the first `update(...)` after `Md5::new()`.
    fn hashed_in_rust(&self, index: usize) -> Option<Range<usize>> {
        let is_path = self.code(index + 1).is(b':') && self.code(index + 2).is(b':');
        if !is_path {
            return None;
        }
        match self.text(index + 3) {
            b"digest" | b"compute" | b"new_with_prefix" => self.call_after(index + 4),
            b"new" => {
                let equals = (index.saturating_sub(4)..index)
                    .rev()
                    .find(|&at| self.code(at).is(b'='))?;
                let name = self.text(equals.checked_sub(1)?);
                let update = (index + 4..index + FARTHEST_UPDATE).find(|&at| {
                    self.code(at).is(b'.')
                        && self.text(at + 1) == b"update"
                        && self.text(at - 1) == name
                })?;
                self.call_after(update + 2)
            }
            _ => None,
        }
    }
}
