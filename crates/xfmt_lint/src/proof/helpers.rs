use std::collections::HashSet;

use crate::code::{Code, word};

use super::{Language, Reader};

const LONGEST_IMPORT: usize = 256;
const SUPPORT: &[&str] = &[
    "test", "util", "helper", "fixture", "support", "common", "harness",
];

impl Reader<'_> {
    /// Notes the functions that a test may leave its checks to: those of this file, and those that
    /// come from other test code.
    pub(super) fn note_helpers(&self) -> HashSet<Code> {
        let mut helpers = HashSet::new();
        for index in 0..self.tokens.len() {
            let code = self.code(index);
            let before = self.previous(index);
            let is_definition = matches!(
                before,
                word::DEF | word::FUNCTION | word::FN | word::CONST | word::LET | word::VAR
            );
            if code.is_word() && is_definition {
                helpers.insert(code);
            }
            if self.language == Language::Rust && self.text(index) == b"use" {
                self.note_rust_import(index, &mut helpers);
            }
            if code == word::FROM {
                match self.language {
                    Language::Python => self.note_python_import(index, &mut helpers),
                    Language::Script => self.note_script_import(index, &mut helpers),
                    Language::Rust | Language::Cpp => {}
                }
            }
        }
        helpers
    }

    /// Notes the names in a `use`, and a `*` when it brings in all of them.
    fn note_rust_import(&self, start: usize, helpers: &mut HashSet<Code>) {
        let end = self.tokens.len().min(start + LONGEST_IMPORT);
        let end = (start..end)
            .find(|&at| self.code(at).is(b';'))
            .unwrap_or(end);
        if (start..end).any(|at| is_test_support(self.text(at))) {
            let names = (start..end).map(|at| self.code(at));
            helpers.extend(names.filter(|code| code.is_word() || code.is(b'*')));
        }
    }

    fn note_python_import(&self, from: usize, helpers: &mut HashSet<Code>) {
        let end = self.tokens.len().min(from + LONGEST_IMPORT);
        let Some(import) = (from..end).find(|&at| self.code(at) == word::IMPORT) else {
            return;
        };
        let is_support = self.code(from + 1).is(b'.')
            || (from + 1..import).any(|at| is_test_support(self.text(at)));
        if !is_support {
            return;
        }
        let mut depth = 0usize;
        for at in import + 1..end {
            let code = self.code(at);
            if depth == 0 && self.starts_line(at) {
                break;
            }
            depth += usize::from(code.opens());
            depth = depth.saturating_sub(usize::from(code.closes()));
            if code.is_word() {
                helpers.insert(code);
            }
        }
    }

    fn note_script_import(&self, from: usize, helpers: &mut HashSet<Code>) {
        if self.code(from + 1) != Code::STRING || !is_test_support(self.text(from + 1)) {
            return;
        }
        for at in (from.saturating_sub(LONGEST_IMPORT)..from).rev() {
            let code = self.code(at);
            if code == word::IMPORT {
                break;
            }
            if code.is_word() {
                helpers.insert(code);
            }
        }
    }
}

fn is_test_support(name: &[u8]) -> bool {
    let name = name.to_ascii_lowercase();
    let name = std::str::from_utf8(&name).unwrap_or_default();
    SUPPORT.iter().any(|part| name.contains(part))
}
