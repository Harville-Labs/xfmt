use std::{collections::HashSet, ops::Range};

use crate::code::{Code, word};

use super::{Language, Reader};

/// Parts of names that check something, or that may.
const CHECKS: &[&str] = &[
    "assert",
    "expect",
    "raises",
    "raised",
    "warns",
    "fail",
    "verif",
    "check",
    "should",
    "ensure",
    "must",
    "compar",
    "match",
    "snapshot",
    "valid",
    "wait",
    "equal",
    "approx",
    "golden",
    "roundtrip",
    "round_trip",
    "prove",
    "confirm",
    "require",
    "panic",
    "unwrap",
    "same",
    "diff",
    "abort",
    "exit",
    "test",
    "satisf",
    "filterwarn",
    "simplefilter",
];

/// Macros of Rust that check nothing.
const PLAIN_MACROS: &[&[u8]] = &[
    b"println",
    b"eprintln",
    b"print",
    b"eprint",
    b"format",
    b"vec",
    b"dbg",
    b"write",
    b"writeln",
    b"concat",
    b"include_str",
    b"include_bytes",
    b"env",
    b"json",
    b"info",
    b"debug",
    b"trace",
    b"warn",
    b"error",
    b"thread_local",
    b"matches",
];

impl Reader<'_> {
    /// Whether anything in a test checks a result, or could leave that to another function.
    pub(super) fn may_check(&mut self, body: Range<usize>) -> bool {
        if body.clone().rev().any(|index| self.checks_by_name(index)) {
            return true;
        }
        let helpers = self.helpers.take().unwrap_or_else(|| self.note_helpers());
        let calls_helper = body
            .into_iter()
            .any(|index| self.code(index).is_word() && self.calls_helper(index, &helpers));
        self.helpers = Some(helpers);
        calls_helper
    }

    fn checks_by_name(&self, index: usize) -> bool {
        let code = self.code(index);
        if !code.is_word() {
            return self.language == Language::Rust && self.may_check_in_rust(index, code);
        }
        matches!(code, word::RAISE | word::THROW | word::YIELD | word::EXCEPT)
            || self.is_check(index)
            || (self.language == Language::Script && self.parses_with_schema(index))
            || (self.language == Language::Rust && self.text(index).starts_with(b"$"))
    }

    /// Whether this is `schema.parse(...)`, which throws when the value doesn't fit.
    fn parses_with_schema(&self, index: usize) -> bool {
        self.previous(index).is(b'.')
            && matches!(self.text(index), b"parse" | b"parseAsync")
            && self.text(index.saturating_sub(2)) != b"JSON"
    }

    fn may_check_in_rust(&self, index: usize, code: Code) -> bool {
        let is_macro =
            code.is(b'!') && self.code(index + 1).is_any(b"([{") && self.previous(index).is_word();
        code.is_any(b"?$") || (is_macro && !PLAIN_MACROS.contains(&self.text(index - 1)))
    }

    /// Whether the name of a function says that it checks something.
    pub(super) fn is_check(&self, index: usize) -> bool {
        let position = self.code(index).0 as usize;
        let mut checks = self.checks.borrow_mut();
        if position >= checks.len() {
            checks.resize(position + 256, None);
        }
        *checks[position].get_or_insert_with(|| names_check(self.text(index)))
    }

    fn calls_helper(&self, index: usize, helpers: &HashSet<Code>) -> bool {
        let next = self.code(index + 1);
        let has_types = next.is(b':') && self.code(index + 3).is(b'<');
        if !next.is_any(b"(!") && !has_types {
            return false;
        }
        if self.previous(index).is(b'.') {
            let receiver = self.text(index.saturating_sub(2));
            return matches!(receiver, b"self" | b"cls" | b"this");
        }
        let is_free = !self.previous(index).is(b':');
        helpers.contains(&self.code(index)) || (is_free && helpers.contains(&Code::symbol(b'*')))
    }
}

/// Whether the name of a function says that it checks something.
pub(crate) fn names_check(name: &[u8]) -> bool {
    let name = name.to_ascii_lowercase();
    let name = std::str::from_utf8(&name).unwrap_or_default();
    name != "await" && CHECKS.iter().any(|part| name.contains(part))
}
