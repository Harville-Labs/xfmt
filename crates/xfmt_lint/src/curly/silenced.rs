use memchr::memmem;

use crate::{Rule, code::word};

use super::Analysis;

const ALLOWED: &str = "Fix the code this silences, then delete the attribute. If the lint is wrong here, say why: `#[allow(..., reason = \"...\")]`.";
const PRAGMA: &str = "This turns the warning off for everything below, also in the files that include this one. Fix the code. If the warning is wrong, put the pragma between `diagnostic push` and `diagnostic pop`.";
/// Lints that report a mistake. `clippy::unwrap_used` is left to the rule `unwrap`.
const MISTAKES: &[&str] = &[
    "invalid_value",
    "static_mut_refs",
    "unused_must_use",
    "warnings",
    "clippy::all",
    "clippy::await_holding_lock",
    "clippy::correctness",
    "clippy::suspicious",
];
/// Lints that report code without an effect, which it may have in another build of the crate.
const LEFTOVERS: &[&str] = &[
    "dead_code",
    "unreachable_code",
    "unreachable_patterns",
    "unused",
    "unused_assignments",
    "unused_imports",
    "unused_mut",
    "unused_variables",
];
/// Lints about names, which only names from another language break. Such bindings are often made
/// by a tool.
const FOREIGN: &[&str] = &[
    "bad_style",
    "nonstandard_style",
    "non_camel_case_types",
    "non_snake_case",
    "non_upper_case_globals",
];
/// Parts of a file that binds to another language, or that comes from another project.
const ORIGINS: &[&str] = &[
    "#[wasm_bindgen",
    "extern \"C\"",
    "opied from ",
    "mported from ",
];
/// Parts of the names of warnings about how a compiler reads C, and not about the code.
const DIALECTS: &[&str] = &[
    "alignment",
    "attributes",
    "extensions",
    "inline",
    "pedantic",
    "pragmas",
    "prototypes",
    "unknown",
];

/// How many tokens `pub(crate) mod name { include` may have.
const LONGEST_MODULE_HEADER: usize = 8;
/// How many attributes an item may have.
const MOST_ATTRIBUTES: usize = 32;
/// How many tokens of the attributes of an item, or of the start of a `trait`, to look through.
const LONGEST_HEADER: usize = 256;

impl Analysis<'_> {
    /// Checks `#[allow(...)]` and `#[expect(...)]`, whose name is at an index.
    pub(super) fn check_allowed(&mut self, attribute: usize, name: usize) {
        let is_wanted = matches!(self.code(name), word::ALLOW | word::EXPECT);
        let Some(close) = self.close_of(name + 1).filter(|_| is_wanted) else {
            return;
        };
        let mut lint = String::new();
        let mut hides_mistakes = false;
        let mut hides_leftovers = false;
        let mut is_foreign = false;
        for at in name + 2..=close {
            if self.code(at).is_any(b",)") {
                hides_mistakes |= MISTAKES.contains(&lint.as_str());
                hides_leftovers |= LEFTOVERS.contains(&lint.as_str());
                is_foreign |= FOREIGN.contains(&lint.as_str());
                lint.clear();
            } else if self.text(at) == "reason" && self.code(at + 1).is(b'=') {
                return;
            } else {
                lint.push_str(self.text(at));
            }
        }
        let item = self.item_after(close + 1);
        let is_reported = hides_mistakes
            || (hides_leftovers && !self.is_unused_by_design(item) && !self.is_built_in_variants());
        if is_reported
            && !is_foreign
            && !self.is_binding(attribute, item)
            && !self.is_test(attribute)
            && !self.is_about_drop(item)
            && !self.is_for_tests(close + 1..item)
            && !self.is_in_macro()
            && !self.test_modules.contain(self.input.path)
        {
            self.report(Rule::Suppression, attribute, ALLOWED);
        }
    }

    /// Whether an item is `impl Drop for` or `fn drop`, which can't return an error.
    fn is_about_drop(&self, item: usize) -> bool {
        let mut words = (item..item + LONGEST_MODULE_HEADER).map(|at| self.text(at));
        words.any(|word| matches!(word, "Drop" | "drop"))
    }

    /// Whether one of these attributes is `#[cfg(test)]` or `#[test]`.
    fn is_for_tests(&self, attributes: std::ops::Range<usize>) -> bool {
        let mut codes = attributes.take(LONGEST_HEADER).map(|at| self.code(at));
        codes.any(|code| matches!(code, word::TEST | word::RSTEST | word::BENCH))
    }

    /// The first token behind the attributes that follow another one.
    fn item_after(&self, attribute_end: usize) -> usize {
        let mut item = attribute_end + 1;
        for _ in 0..MOST_ATTRIBUTES {
            if !self.code(item).is(b'#') || !self.code(item + 1).is(b'[') {
                break;
            }
            let close = self.close_of(item + 1);
            item = close.map_or(self.tokens.len(), |close| close + 1);
        }
        item
    }

    /// Whether this is about a whole file that binds to another language or was copied, or about a module
    /// that a build script writes.
    fn is_binding(&mut self, attribute: usize, item: usize) -> bool {
        let is_file = self.code(attribute + 1).is(b'!');
        let mut words = (item..item + LONGEST_MODULE_HEADER).map(|at| self.text(at));
        let is_included = words.any(|word| word == "mod") && words.any(|word| word == "include");
        is_file && self.holds_foreign_code() || is_included
    }

    fn holds_foreign_code(&mut self) -> bool {
        let source = self.input.source;
        let has = |part: &&str| memmem::find(source, part.as_bytes()).is_some();
        *self
            .state
            .holds_foreign_code
            .get_or_insert_with(|| FOREIGN.iter().chain(ORIGINS).any(has))
    }

    fn is_built_in_variants(&mut self) -> bool {
        let (path, source) = (self.input.path, self.input.source);
        *self
            .state
            .is_built_in_variants
            .get_or_insert_with(|| self.variants.are_possible(path, source))
    }

    /// Whether an item is a parameter that a trait only names, or a value that an `enum` lists
    /// because another program may send it.
    fn is_unused_by_design(&self, item: usize) -> bool {
        let is_value = self.code(item).is_word() && self.code(item + 1).is(b'=');
        let in_trait = self.enclosing().is_some_and(|open| {
            let header = self.statement_before(open).unwrap_or(open);
            (header..open)
                .take(LONGEST_HEADER)
                .any(|at| self.text(at) == "trait")
        });
        is_value || in_trait
    }

    /// Checks `#pragma GCC diagnostic ignored`, which lasts until a `pop`.
    pub(super) fn check_pragma(&mut self, index: usize) {
        let is_diagnostic =
            matches!(self.text(index + 2), "GCC" | "clang") && self.text(index + 3) == "diagnostic";
        if !is_diagnostic {
            return;
        }
        match self.text(index + 4) {
            "push" => self.state.has_pushed = true,
            "ignored"
                if !self.state.has_pushed
                    && !self.is_test(index)
                    && !DIALECTS
                        .iter()
                        .any(|part| self.text(index + 5).contains(part)) =>
            {
                self.report(Rule::Suppression, index, PRAGMA);
            }
            _ => {}
        }
    }
}
