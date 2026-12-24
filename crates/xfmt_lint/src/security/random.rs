use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Scan, python_hash::simplified};

const PYTHON: &str = "`random` is predictable, so an attacker can guess this secret. Use `secrets.token_urlsafe()` or `secrets.choice(...)`.";
const NODE: &str = "`Math.random` is predictable, so an attacker can guess this secret. Use `crypto.randomUUID()` or `crypto.getRandomValues(...)`.";
const TEMPORARY: &str = "Another program can create this file first, because its name is only a guess. Use `tempfile.NamedTemporaryFile()`, or a path inside `tempfile.mkdtemp()`.";
const TEMPORARY_C: &str = "Another program can create this file first, because its name is only a guess. Use `mkstemp`, which also opens the file.";
const FARTHEST_NAME: usize = 40;
const FARTHEST_FUNCTION: usize = 1024;
/// Names that only say so where a program makes the value.
const MADE: &[&str] = &["nonce", "sessionid", "pincode"];
const ALPHABETS: &[&[u8]] = &[
    b"ascii_letters",
    b"ascii_lowercase",
    b"ascii_uppercase",
    b"digits",
    b"hexdigits",
    b"letters",
    b"printable",
    b"punctuation",
    b"alphabet",
    b"chars",
    b"characters",
];
const MAKERS: &[&[u8]] = &[
    b"generate",
    b"create",
    b"make",
    b"new",
    b"random",
    b"build",
    b"gen",
];
const GENERATORS: &[&[u8]] = &[
    b"choice",
    b"choices",
    b"randint",
    b"random",
    b"randrange",
    b"getrandbits",
    b"sample",
    b"randbytes",
];
const SECRETS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "secretkey",
    "apikey",
    "otp",
    "salt",
    "csrftoken",
    "sessiontoken",
    "accesstoken",
    "authtoken",
    "resettoken",
    "refreshtoken",
    "verificationcode",
    "invitecode",
    "resetcode",
];

impl Scan<'_> {
    pub(super) fn check_random(&mut self, index: usize, code: Code) {
        match (self.language, code) {
            (Language::Python, word::RANDOM) => {
                if !self.previous(index).is(b'.')
                    && self.code(index + 1).is(b'.')
                    && GENERATORS.contains(&self.text(index + 2))
                    && (self.fills_secret(index) || self.makes_secret(index))
                {
                    self.report(Rule::WeakRandom, index, PYTHON);
                }
            }
            (Language::TypeScript, word::MATH_OBJECT) => {
                if self.code(index + 1).is(b'.')
                    && self.code(index + 2) == word::RANDOM
                    && self.makes_credential(index)
                {
                    self.report(Rule::WeakRandom, index, NODE);
                }
            }
            (Language::Python, word::MKTEMP) => {
                let has_folder = self
                    .arguments(index + 1)
                    .iter()
                    .any(|argument| argument.name.is_some_and(|name| self.text(name) == b"dir"));
                if self.is_in(index, &[b"tempfile"]) && self.code(index + 1).is(b'(') && !has_folder
                {
                    self.report(Rule::PredictableFile, index, TEMPORARY);
                }
            }
            (Language::C, word::MKTEMP | word::TMPNAM | word::TEMPNAM) => {
                let previous = self.previous(index);
                let is_declared = previous.is_any(b"*.>:")
                    || previous == Code::ARROW
                    || (previous.is_word() && previous != word::RETURN);
                if self.code(index + 1).is(b'(') && !is_declared {
                    self.report(Rule::PredictableFile, index, TEMPORARY_C);
                }
            }
            _ => {}
        }
    }

    /// Whether a line of Python puts characters or numbers together as a secret.
    fn makes_secret(&self, index: usize) -> bool {
        let names = [
            self.filled(index),
            self.function_around(index).map(|at| at..at + 1),
        ];
        let mut names = names.into_iter().flatten().flatten();
        names.any(|at| {
            let name = simplified(self.text(at));
            names_secret(self.text(at))
                || MADE.iter().any(|secret| name.ends_with(secret))
                || (name.ends_with("token") && self.picks_characters(index))
        })
    }

    /// Whether a call such as `random.choice(...)` picks letters or digits, not words of a text.
    fn picks_characters(&self, index: usize) -> bool {
        let is_number =
            !self.text(index + 2).starts_with(b"choice") && self.text(index + 2) != b"sample";
        let pool = self.first_argument(index + 3).map(|pool| {
            let is_characters =
                |at: usize| self.code(at).is_string() || ALPHABETS.contains(&self.text(at));
            let assigned =
                (pool.len() == 1).then(|| self.assigned(pool.start, self.text(pool.start)));
            let mut tokens = assigned.flatten().into_iter().flatten().chain(pool);
            tokens.any(is_characters)
        });
        is_number || pool == Some(true)
    }

    /// The name that a line of Python sets, or the key of a dictionary before the value.
    pub(super) fn filled(&self, index: usize) -> Option<Range<usize>> {
        let first = index.saturating_sub(FARTHEST_NAME);
        let start = (first..=index).rev().find(|&at| {
            self.tokens[at].starts_line() && self.enclosing(at).is_none_or(|open| open < first)
        });
        let start = start.unwrap_or(first);
        for at in (start..index).rev() {
            if self.code(at) == Code::STRING && self.code(at + 1).is(b':') {
                return Some(at..at + 1);
            }
        }
        let equals = (start..index).find(|&at| self.code(at).is(b'='))?;
        let end = (start..equals)
            .find(|&at| self.code(at).is_any(b":("))
            .unwrap_or(equals);
        (end > start).then(|| end - 1..end)
    }

    /// The name of the function that a line of Python is in.
    pub(super) fn function_around(&self, index: usize) -> Option<usize> {
        let indent = self.line_indent(index);
        let first = index.saturating_sub(FARTHEST_FUNCTION);
        let keyword = (first..index)
            .rev()
            .find(|&at| self.code(at) == word::DEF && self.line_indent(at) < indent)?;
        Some(keyword + 1)
    }

    /// Whether a script keeps this under the name of a secret, or does it in a function that makes
    /// one, such as `generateToken`.
    fn makes_credential(&self, index: usize) -> bool {
        let is_made = || {
            self.maker(index).is_some_and(|name| {
                let is_maker = |verb: &&[u8]| {
                    name.len() > verb.len() && name[..verb.len()].eq_ignore_ascii_case(verb)
                };
                MAKERS.iter().any(is_maker) && names_credential(name)
            })
        };
        self.kept_as(index).is_some_and(names_credential) || is_made()
    }

    /// Whether the statement or property that holds this token names a secret.
    fn fills_secret(&self, index: usize) -> bool {
        self.kept_as(index).is_some_and(names_secret)
    }

    /// The name that the statement or property sets that holds this token.
    pub(super) fn kept_as(&self, index: usize) -> Option<&[u8]> {
        let first = index.saturating_sub(FARTHEST_NAME);
        for at in (first + 1..index).rev() {
            let code = self.code(at);
            let sets = code.is(b'=') || (code.is(b':') && self.language == Language::TypeScript);
            let is_keyword = self.language == Language::Python
                && code.is(b'=')
                && self
                    .enclosing(at)
                    .is_some_and(|open| open >= first && self.code(open).is(b'('))
                && !names_secret(self.text(at - 1));
            if sets && !is_keyword {
                return Some(self.text(at - 1));
            }
            if code.is(b';') || code.is_any(b"{}") {
                return None;
            }
        }
        None
    }
}

/// Whether a name is that of something that lets a person in. A `token` may also be a word that a
/// parser reads, so this only suits a name that holds a random number or a hash.
pub(crate) fn names_credential(name: &[u8]) -> bool {
    let is_end = |end: &str| {
        let start = name.len().saturating_sub(end.len());
        name[start..].eq_ignore_ascii_case(end.as_bytes())
    };
    let ends = ["token", "sessionid", "session_id", "passphrase"];
    ends.into_iter().any(is_end) || names_secret(name)
}

pub(crate) fn names_secret(name: &[u8]) -> bool {
    let name: String = String::from_utf8_lossy(name)
        .chars()
        .filter(|letter| letter.is_ascii_alphanumeric())
        .map(|letter| letter.to_ascii_lowercase())
        .collect();
    SECRETS.iter().any(|secret| name.ends_with(secret))
}
