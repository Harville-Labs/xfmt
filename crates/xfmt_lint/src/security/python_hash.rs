use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Scan};

const PASSWORD: &str = "MD5 and SHA-1 are so fast that a stolen hash gives the password away. Use `hashlib.scrypt(...)` with a salt, or Argon2.";
const SECRET: &str = "MD5 and SHA-1 are broken, so this doesn't protect the secret. Use `hashlib.sha256(...)`, or `hmac` with SHA-256 for a signature.";
const PASSWORDS: &[&str] = &["password", "passwd", "passphrase", "pwd"];
const SECRETS: &[&str] = &[
    "apikey",
    "credential",
    "credentials",
    "privatekey",
    "secret",
    "secretkey",
    "signature",
    "token",
];
const BROKEN: &[&[u8]] = &[b"md5", b"sha1"];

impl Scan<'_> {
    pub(super) fn check_python_hash(&mut self, index: usize, code: Code) {
        if self.language != Language::Python {
            return;
        }
        let open = index + 1;
        let is_broken = match code {
            word::MD5 | word::SHA1 => {
                self.is_in(index, &[b"hashlib"])
                    || (!self.previous(index).is(b'.') && self.imports_hashlib())
            }
            word::HASHLIB => {
                let names_broken =
                    |name: &[u8]| BROKEN.contains(&name.to_ascii_lowercase().as_slice());
                if self.text(index + 2) == b"new"
                    && self.literal(index + 4).is_some_and(names_broken)
                {
                    return self.check_hashed(index, index + 3);
                }
                false
            }
            _ => false,
        };
        if is_broken {
            self.check_hashed(index, open);
        }
    }

    fn check_hashed(&mut self, index: usize, open: usize) {
        if !self.code(open).is(b'(') {
            return;
        }
        let Some(close) = self.close_of(open) else {
            return;
        };
        let is_harmless = (open..close)
            .any(|at| self.text(at) == b"usedforsecurity" && self.is_set(at, word::FALSE));
        if is_harmless {
            return;
        }
        let target = self.filled(index);
        let function = self.function_around(index).map(|name| name..name + 1);
        let places: [Option<Range<usize>>; 3] = [Some(open + 1..close), target, function];
        let mut found = places.into_iter().flatten().flatten();
        let secret = found.find_map(|at| self.kind_of_secret(at));
        if let Some(message) = secret {
            self.report(Rule::WeakHash, index, message);
        }
    }

    fn kind_of_secret(&self, index: usize) -> Option<&'static str> {
        let code = self.code(index);
        if !code.is_word() || self.code(index + 1).is(b'(') && self.previous(index) != word::DEF {
            return None;
        }
        let name = simplified(self.text(index));
        let name = name.strip_suffix("hash").unwrap_or(&name);
        let ends_with = |names: &[&str]| names.iter().any(|secret| name.ends_with(secret));
        if ends_with(PASSWORDS) {
            Some(PASSWORD)
        } else if ends_with(SECRETS) {
            Some(SECRET)
        } else {
            None
        }
    }

    fn imports_hashlib(&mut self) -> bool {
        let source = self.source;
        *self
            .imports_hashlib
            .get_or_insert_with(|| memchr::memmem::find(source, b"from hashlib import").is_some())
    }
}

/// A name in lower case, without what separates its words.
pub(super) fn simplified(name: &[u8]) -> String {
    let letters = name.iter().filter(|byte| byte.is_ascii_alphanumeric());
    letters
        .map(|byte| char::from(byte.to_ascii_lowercase()))
        .collect()
}
