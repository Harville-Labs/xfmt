use std::ops::Range;

use memchr::memmem;

use crate::{
    Rule,
    code::{Code, word},
    fix::Edit,
};

use super::Analysis;

const FIRST_WITH_BARS: u32 = 10;
/// Classes with a lower-case name.
const CLASSES: &[&str] = &[
    "date",
    "datetime",
    "defaultdict",
    "deque",
    "device",
    "dtype",
    "ndarray",
    "time",
    "timedelta",
    "timezone",
    "tzinfo",
];
const TYPES: &[Code] = &[
    word::BOOL,
    word::BYTEARRAY,
    word::BYTES,
    word::COMPLEX,
    word::DICT,
    word::FLOAT,
    word::FROZENSET,
    word::INT,
    word::LIST,
    word::MEMORYVIEW,
    word::OBJECT,
    word::RANGE,
    word::SET,
    word::SLICE,
    word::STR,
    word::TUPLE,
    word::TYPE,
];
/// Functions of `threading` and `multiprocessing` with the name of a class. `|` fails on them.
const FACTORIES: &[&str] = &["Lock", "RLock"];
const PROCESS_FACTORIES: &[&str] = &[
    "Array",
    "Barrier",
    "BoundedSemaphore",
    "Condition",
    "Event",
    "JoinableQueue",
    "Manager",
    "Pool",
    "Queue",
    "Semaphore",
    "SimpleQueue",
    "Value",
];
/// Libraries that read annotations while the program runs, which fails before Python 3.10.
const READ_ANNOTATIONS: &[&[u8]] = &[
    b"attr",
    b"beartype",
    b"cattrs",
    b"click",
    b"cyclopts",
    b"fastapi",
    b"get_type_hints",
    b"litestar",
    b"msgspec",
    b"ninja",
    b"pydantic",
    b"sqlalchemy",
    b"sqlmodel",
    b"strawberry",
    b"typeguard",
    b"typer",
];

/// What a file imports from `typing`, and whether it may write `X | Y`.
#[derive(Debug, Clone, Default)]
pub(super) struct Unions {
    pub(super) imports_optional: bool,
    pub(super) imports_union: bool,
    /// The `t` of `import typing as t`.
    pub(super) typing_alias: Option<Code>,
    pub(super) are_annotations_lazy: bool,
    /// Whether the file may use `|`, once a type has asked.
    may_use_bars: Option<bool>,
    /// Names that stand for the text of a type, on which `|` fails.
    texts: Vec<Code>,
}

impl Analysis<'_> {
    /// Checks a type for `Optional[A]` and `Union[A, B]`.
    pub(super) fn check_unions(&mut self, from: usize, to: usize) {
        let mut at = from;
        while at < to {
            let code = self.code(at);
            let is_call = code.is(b'(') && at > from && self.code(at - 1).ends_python_operand();
            if is_call {
                at = self.brackets.close_of(at);
            } else if matches!(code, word::OPTIONAL | word::UNION) && self.code(at + 1).is(b'[') {
                self.check_union(at, code == word::OPTIONAL);
            }
            at += 1;
        }
    }

    fn check_union(&mut self, name: usize, is_optional: bool) {
        let is_member = name > 0 && self.code(name - 1).is(b'.');
        let is_typing = if is_member {
            name > 1
                && (matches!(self.text(name - 2), "typing" | "typing_extensions")
                    || self.unions.typing_alias == Some(self.code(name - 2)))
        } else if is_optional {
            self.unions.imports_optional
        } else {
            self.unions.imports_union
        };
        let open = name + 1;
        let close = self.brackets.close_of(open);
        if !is_typing || self.code(close + 1).is_any(b"[.(") || !self.may_use_bars() {
            return;
        }
        let parts = self.parts_of_call(open);
        let has_type = parts.iter().any(|part| self.code(part.start) != word::NONE);
        let has_enough = parts.len() == 1 || (!is_optional && parts.len() > 1);
        if !has_enough || !has_type || !parts.iter().all(|part| self.is_type(part)) {
            return;
        }
        let first = if is_member { name - 2 } else { name };
        let edits = self.bars(first, close, &parts, is_optional);
        let message = match (is_optional, parts.len()) {
            (true, _) => "Write `X | None` instead of `Optional[X]`.",
            (false, 1) => "Write `X` instead of `Union[X]`.",
            (false, _) => "Write `X | Y` instead of `Union[X, Y]`.",
        };
        self.report_with(Rule::OldUnion, first, message, edits);
    }

    fn bars(
        &self,
        first: usize,
        close: usize,
        parts: &[Range<usize>],
        is_optional: bool,
    ) -> Vec<Edit> {
        let (start, end) = (self.tokens[first].start(), self.tokens[close].end());
        if self.layout.has_comment(start..end) {
            return Vec::new();
        }
        let mut edits = Vec::new();
        let mut last_end = start;
        for (index, part) in parts.iter().enumerate() {
            let separator = if index == 0 { "" } else { " | " };
            let part_start = self.tokens[part.start].start();
            edits.push(Edit::replace(last_end, part_start, separator));
            last_end = self.tokens[part.end - 1].end();
        }
        let tail = if is_optional { " | None" } else { "" };
        edits.push(Edit::replace(last_end, end, tail));
        edits
    }

    fn may_use_bars(&mut self) -> bool {
        if let Some(known) = self.unions.may_use_bars {
            return known;
        }
        let is_new = self
            .oldest_python()
            .is_some_and(|oldest| oldest >= FIRST_WITH_BARS);
        let may_use = self.is_stub
            || is_new
            || (self.unions.are_annotations_lazy
                && !READ_ANNOTATIONS
                    .iter()
                    .any(|library| memmem::find(self.source, library).is_some()));
        self.unions.may_use_bars = Some(may_use);
        if may_use {
            self.unions.texts = self.names_of_texts();
        }
        may_use
    }

    fn names_of_texts(&self) -> Vec<Code> {
        let is_text = |index: &usize| {
            self.tokens[*index].starts_line()
                && self.code(index + 1).is(b'=')
                && self.code(index + 2).is_string()
        };
        let names = (0..self.tokens.len()).filter(is_text);
        let mut names: Vec<_> = names.map(|index| self.code(index)).collect();
        names.sort_unstable();
        names
    }

    /// Whether an expression is surely a type that has `|`, and not text or a function.
    fn is_type(&self, tokens: &Range<usize>) -> bool {
        let mut at = tokens.start;
        loop {
            if self.code(at) == word::NONE {
                at += 1;
            } else {
                let first = at;
                while self.code(at).is_python_name() && self.code(at + 1).is(b'.') {
                    at += 2;
                }
                if !self.names_type(first, at) {
                    return false;
                }
                at += 1;
                if at < tokens.end && self.code(at).is(b'[') {
                    at = self.brackets.close_of(at) + 1;
                }
            }
            if at == tokens.end {
                return true;
            }
            if at > tokens.end || !self.code(at).is(b'|') {
                return false;
            }
            at += 1;
        }
    }

    fn names_type(&self, first: usize, last: usize) -> bool {
        let code = self.code(last);
        let name = self.text(last);
        if !code.is_python_name() {
            return false;
        }
        let is_factory = FACTORIES.contains(&name)
            || (PROCESS_FACTORIES.contains(&name) && self.interner.knows(b"multiprocessing"));
        let is_text = first == last && self.unions.texts.binary_search(&code).is_ok();
        let is_class = name.trim_start_matches('_').starts_with(char::is_uppercase)
            || (first == last && TYPES.contains(&code))
            || CLASSES.contains(&name);
        is_class && !is_factory && !is_text
    }
}
