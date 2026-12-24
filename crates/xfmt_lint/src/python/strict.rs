use std::ops::Range;

use crate::{Rule, code::word};

use super::{Analysis, blocks::BlockKind, names::ScopeKind};

const DROPS: &str = "`python -O` removes every `assert`, and this check with it.";
const NARROWS: &str = "which type checkers understand too";
const ZIP: &str = "`zip` stops at the shortest list and drops the rest of the others. Pass `strict=True`, or `strict=False` if that is meant.";
const PAIRS: &str = "Use `itertools.pairwise(...)`, which says that this goes over neighbours.";
const CACHED: &str = "This cache keeps every object it was called on alive until the program ends. Use `functools.cached_property`, or cache a function outside the class.";
const ENDLESS: &[&str] = &["count", "cycle", "repeat"];
const FIRST_WITH_STRICT: u32 = 10;
const LONGEST_QUOTE: usize = 40;

impl Analysis<'_> {
    pub(super) fn check_assert(&mut self, at: usize, end: usize) {
        if self.is_test_code || self.is_stub || self.block().around.is_test || at + 1 >= end {
            return;
        }
        let part = |tokens: Range<usize>| {
            let (first, last) = (self.tokens[tokens.start], self.tokens[tokens.end - 1]);
            let text = &self.source[first.start()..last.end()];
            let text = std::str::from_utf8(text).unwrap_or_default();
            let is_short = !text.contains('\n') && text.len() <= LONGEST_QUOTE;
            is_short.then_some(text)
        };
        let condition = at + 1..self.end_of_part(at + 1, end, b",");
        let last = condition.end - 1;
        let is_combined = condition
            .clone()
            .any(|index| matches!(self.code(index), word::AND | word::OR | word::IF));
        let is_not_none = condition.len() > 3
            && !is_combined
            && self.code(last) == word::NONE
            && self.code(last - 1) == word::NOT
            && self.code(last - 2) == word::IS;
        let is_instance = self.code(at + 1) == word::ISINSTANCE
            && self.code(at + 2).is(b'(')
            && self.brackets.close_of(at + 2) == last;
        let better = if self.code(at + 1) == word::FALSE && condition.len() == 1 {
            "Write `raise AssertionError(...)`.".to_owned()
        } else if is_not_none {
            let value = part(at + 1..last - 2).unwrap_or("value");
            format!("Write `if {value} is None: raise ValueError(...)`, {NARROWS}.")
        } else if is_instance {
            let call = part(condition).unwrap_or("isinstance(...)");
            format!("Write `if not {call}: raise TypeError(...)`, {NARROWS}.")
        } else {
            "Write `if not ...: raise ValueError(...)`.".to_owned()
        };
        self.report(Rule::UnsafeAssert, at, format!("{DROPS} {better}"));
    }

    pub(super) fn check_zip(&mut self, index: usize) {
        let arguments = self.parts_of_call(index + 1);
        let is_endless = |argument: &Range<usize>| {
            let mut name = argument.start;
            while self.code(name + 1).is(b'.') {
                name += 2;
            }
            self.code(name + 1).is(b'(') && ENDLESS.contains(&self.text(name))
        };
        if arguments.len() < 2
            || self.has_argument(index + 1, "strict")
            || arguments.iter().any(is_endless)
            || self
                .oldest_python()
                .is_some_and(|oldest| oldest < FIRST_WITH_STRICT)
        {
            return;
        }
        let is_pairs = arguments.len() == 2 && self.is_rest_of(&arguments[0], &arguments[1]);
        let message = if is_pairs { PAIRS } else { ZIP };
        self.report(Rule::LooseZip, index, message);
    }

    /// Whether the second value is the first one with `[1:]` after it.
    fn is_rest_of(&self, whole: &Range<usize>, rest: &Range<usize>) -> bool {
        let name = whole.len();
        rest.len() == name + 4
            && self.code(rest.start + name).is(b'[')
            && self.text(rest.start + name + 1) == "1"
            && self.code(rest.start + name + 2).is(b':')
            && whole
                .clone()
                .zip(rest.clone())
                .all(|(left, right)| self.text(left) == self.text(right))
    }

    /// Notes a decorator that keeps the results of the function below it.
    pub(super) fn note_cache(&mut self, at: usize, end: usize) {
        let is_qualified = self.text(at + 1) == "functools" && self.code(at + 2).is(b'.');
        let name = if is_qualified { at + 3 } else { at + 1 };
        let is_cache = matches!(self.text(name), "cache" | "lru_cache")
            && (name + 1 == end || self.code(name + 1).is(b'('));
        if is_cache && (is_qualified || self.imports_functools) {
            self.cache = Some(at);
        }
    }

    /// Checks a method below `@functools.lru_cache`, whose cache holds on to `self`.
    pub(super) fn check_cached_method(&mut self, outer: u32, open: usize) {
        let Some(cache) = self.cache.take() else {
            return;
        };
        let is_method = self.names.scopes[outer as usize].kind == ScopeKind::Class
            && self.text(open + 1) == "self";
        let class = self.blocks.iter().rev();
        let is_enum = class
            .take_while(|block| block.kind != BlockKind::Function)
            .find(|block| block.kind == BlockKind::Class)
            .is_some_and(|class| class.is_enum);
        if is_method && !is_enum {
            self.report(Rule::CachedMethod, cache, CACHED);
        }
    }
}
