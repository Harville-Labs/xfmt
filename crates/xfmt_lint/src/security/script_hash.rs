use std::ops::Range;

use memchr::memmem;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Scan, random::names_credential};

const SECRET: &str = "MD5 and SHA-1 are fast and broken, so an attacker can find the secret behind this hash. Use `scrypt` or Argon2 for a password, and SHA-256 for a random token.";
const SIGNATURE: &str = "MD5 and SHA-1 are broken, so an attacker can make another text with the same signature. Sign with SHA-256.";
const BROKEN: &[&[u8]] = &[b"md5", b"sha1", b"sha-1"];
const FARTHEST_UPDATE: usize = 256;
const LONGEST_HEADER: usize = 64;
const MOST_BLOCKS: usize = 4;

impl Scan<'_> {
    pub(super) fn check_script_hash(&mut self, index: usize, code: Code) {
        if self.language != Language::TypeScript || !self.code(index + 1).is(b'(') {
            return;
        }
        let is_function = !matches!(self.previous(index), word::FUNCTION | word::NEW);
        let hashed = match code {
            word::CREATE_SIGN if self.names_broken(index + 2) => {
                self.report(Rule::WeakHash, index, SIGNATURE);
                return;
            }
            word::CREATE_HASH if self.names_broken(index + 2) => self.updates(index),
            word::MD5 | word::SHA1 | word::MD5_C | word::SHA1_C if is_function => {
                self.inside(index + 1).into_iter().collect()
            }
            _ => return,
        };
        let is_hash = |value: &Range<usize>| {
            matches!(
                self.code(value.start),
                word::MD5 | word::SHA1 | word::MD5_C | word::SHA1_C
            )
        };
        let mut hashed = hashed.into_iter().filter(|value| !is_hash(value));
        let is_secret = hashed.any(|value| self.holds_script_credential(value))
            || self.kept_as(index).is_some_and(names_hashed_credential)
            || self.maker(index).is_some_and(names_hashed_credential);
        let asks_about_breaches = || {
            let asks = || memmem::find(self.source, b"pwnedpasswords").is_some();
            *self.asks_about_breaches.get_or_init(asks)
        };
        if is_secret && !asks_about_breaches() {
            self.report(Rule::WeakHash, index, SECRET);
        }
    }

    fn names_broken(&self, index: usize) -> bool {
        self.literal(index).is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            BROKEN.iter().any(|broken| name.ends_with(broken))
                || (name.starts_with(b"md5") || name.starts_with(b"sha1"))
        })
    }

    fn inside(&self, open: usize) -> Option<Range<usize>> {
        Some(open + 1..self.close_of(open)?)
    }

    /// What goes into a hash, in the same expression or in later lines.
    fn updates(&self, index: usize) -> Vec<Range<usize>> {
        let mut values = Vec::new();
        let Some(mut end) = self.close_of(index + 1) else {
            return values;
        };
        while self.code(end + 1).is(b'.')
            && self.text(end + 2) == b"update"
            && let Some(value) = self.inside(end + 3)
        {
            end = value.end;
            values.push(value);
        }
        if values.is_empty()
            && let Some(name) = self.kept_as(index)
        {
            let updates = (end..end + FARTHEST_UPDATE).filter(|&at| {
                self.text(at) == name
                    && self.code(at + 1).is(b'.')
                    && self.text(at + 2) == b"update"
            });
            values.extend(updates.filter_map(|at| self.inside(at + 3)));
        }
        values
    }

    fn holds_script_credential(&self, value: Range<usize>) -> bool {
        value.into_iter().any(|at| {
            let code = self.code(at);
            let text = self.text(at);
            if code.is_word() {
                return !self.code(at + 1).is_any(b"(.") && names_secret_input(text);
            }
            code == Code::STRING
                && text.starts_with(b"`")
                && memmem::find_iter(text, b"${").any(|open| {
                    let inner = &text[open + 2..];
                    let end = memchr::memchr(b'}', inner).unwrap_or(0);
                    names_secret_input(inner[..end].trim_ascii())
                })
        })
    }

    /// The name of the function that holds a token, unless a callback is in between.
    pub(super) fn maker(&self, index: usize) -> Option<&[u8]> {
        let mut at = index;
        for _ in 0..MOST_BLOCKS {
            let open = self.enclosing(at)?;
            at = open;
            if !self.code(open).is(b'{') {
                continue;
            }
            let first = open.saturating_sub(LONGEST_HEADER);
            let start = (first..open)
                .rev()
                .find(|&at| self.code(at).is_any(b";}"))
                .map_or(first, |at| at + 1);
            let mut header = start..open;
            let name = header.find(|&at| {
                let next = self.code(at + 1);
                let is_method = next.is(b'(') && self.previous(open) != Code::ARROW;
                let code = self.code(at);
                code.is_word()
                    && !matches!(
                        code,
                        word::IF | word::FOR | word::WHILE | word::SWITCH | word::CATCH
                    )
                    && (is_method || (next.is(b'=') && self.is_arrow_to(at, open)))
            });
            if let Some(name) = name {
                return Some(self.text(name));
            }
        }
        None
    }

    fn is_arrow_to(&self, name: usize, open: usize) -> bool {
        self.previous(open) == Code::ARROW
            && (self.code(name + 2).is(b'(') || self.code(name + 2) == word::ASYNC)
    }
}

/// Salts are no secret, and go into hashes that aren't about one.
fn names_secret_input(name: &[u8]) -> bool {
    names_credential(name) && !name.to_ascii_lowercase().ends_with(b"salt")
}

/// Whether a name is that of the hash of a secret, such as `passwordHash` or `hashToken`.
fn names_hashed_credential(name: &[u8]) -> bool {
    let name = name.to_ascii_lowercase();
    let is_hash = name.starts_with(b"hash") || name.ends_with(b"hash");
    let rest = name.strip_suffix(b"hash").unwrap_or(&name);
    is_hash && names_secret_input(rest.strip_suffix(b"_").unwrap_or(rest))
}
