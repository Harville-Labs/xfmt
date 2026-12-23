use std::ops::Range;

use super::{Language, Reader};

/// Words of a name that say a test only has to finish.
const FINISHES: &[&str] = &[
    "smoke",
    "race",
    "races",
    "concurrent",
    "concurrently",
    "concurrency",
    "nil",
    "smoketest",
    "compile",
    "compiles",
    "compilation",
    "runs",
    "works",
    "valid",
    "ok",
    "issue",
    "regression",
    "regress",
    "fuzz",
    "stress",
    "deadlock",
    "success",
    "successful",
    "successfully",
    "succeeds",
    "pass",
    "passes",
    "passing",
    "clean",
    "cleanly",
    "accept",
    "accepts",
    "accepted",
    "allow",
    "allows",
    "allowed",
    "tolerates",
    "safe",
    "safely",
    "assignability",
    "send",
    "sync",
    "unpin",
];
const NEGATIONS: &[&str] = &[
    "no", "not", "non", "without", "never", "doesnt", "dont", "wont", "t", "cannot",
];
const TROUBLES: &[&str] = &[
    "error",
    "exception",
    "raise",
    "throw",
    "crash",
    "panic",
    "fail",
    "warn",
    "leak",
    "hang",
    "break",
    "segfault",
    "overflow",
    "explode",
];
const REMARKS: &[&str] = &[
    "smoke",
    "smoketest",
    "non-panic",
    "data race",
    "race detector",
    "deadlock",
    "not raise",
    "not throw",
    "not panic",
    "not crash",
    "not fail",
    "no error",
    "no exception",
    "no crash",
    "no panic",
    "n't raise",
    "n't throw",
    "n't panic",
    "n't crash",
    "n't error",
    "n't fail",
    "without error",
    "without raising",
    "without panic",
    "compiles",
    "to compile",
    "should work",
    "should succeed",
    "should pass",
    "segfault",
    "used to ",
    "none of these",
    "no warning",
    "no longer",
    "without exception",
    "without an exception",
    "without a warning",
    "not warn",
    " work",
    " accept",
    "leak",
    "choke",
    "can be ",
    " ok ",
    "just works",
    "has been resolved",
    "regression",
    "gh-",
    "gh#",
    "ticket",
    "issue",
    "bug",
    "should compile",
    "@ts-expect-error",
];

impl Reader<'_> {
    /// Whether the name of a test, or a remark in it, says that it only has to finish.
    pub(super) fn says_it_only_finishes(&self, name: usize, body: &Range<usize>) -> bool {
        let start = self.tokens[body.start].start();
        let end = self.tokens[body.end - 1].end();
        let line = memchr::memchr(b'\n', &self.source[end..]).unwrap_or(0);
        let from = self.tokens[name].end();
        only_has_to_finish(self.text(name), &self.source[from.min(start)..end + line])
    }

    /// Whether the compiler is what a test puts to work.
    pub(super) fn is_for_the_compiler(&self, body: &Range<usize>) -> bool {
        match self.language {
            Language::Rust => body.clone().any(|at| {
                let discards = (self.text(at) == b"let" && self.text(at + 1).starts_with(b"_"))
                    || (self.text(at) == b"_" && self.code(at + 1).is(b'='));
                let has_attribute = self.code(at).is(b'#') && self.code(at + 1).is_any(b"[!");
                let only_names_types = self.code(at).is(b'>')
                    && self.code(at + 1).is(b'(')
                    && self.code(at + 2).is(b')')
                    && self.code(at + 3).is_any(b";}");
                discards || has_attribute || only_names_types || self.text(at) == b"loom"
            }),
            Language::Script => body
                .clone()
                .any(|at| self.starts_line(at) && self.text(at) == b"type"),
            Language::Python => {
                let mut lines = body.clone().filter(|&at| self.starts_line(at));
                lines.all(|at| matches!(self.text(at), b"import" | b"from"))
            }
            Language::Cpp => body
                .clone()
                .any(|at| self.previous(at).is(b'(') && self.text(at) == b"void"),
        }
    }
}

/// Whether the name of a test, or a remark in its text, says that it only has to finish.
pub(crate) fn only_has_to_finish(name: &[u8], text: &[u8]) -> bool {
    let name = split_words(&String::from_utf8_lossy(name));
    let words = || name.split_ascii_whitespace();
    let has_trouble = words().any(|word| TROUBLES.iter().any(|part| word.starts_with(part)));
    let is_negated = words().any(|word| NEGATIONS.contains(&word));
    let text = String::from_utf8_lossy(text).to_ascii_lowercase();
    words().any(|word| FINISHES.contains(&word))
        || (has_trouble && is_negated)
        || REMARKS.iter().any(|remark| text.contains(remark))
}

/// The words of `someName`, `some_name` or `some name`, in lowercase and with spaces between.
fn split_words(name: &str) -> String {
    let mut words = String::with_capacity(name.len() + 8);
    let mut was_lowercase = false;
    for letter in name.chars() {
        if letter.is_ascii_uppercase() && was_lowercase {
            words.push(' ');
        }
        was_lowercase = letter.is_ascii_lowercase();
        words.push(if letter.is_ascii_alphabetic() {
            letter.to_ascii_lowercase()
        } else {
            ' '
        });
    }
    words
}
