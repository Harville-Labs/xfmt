//! Finds tests that pass whatever the code does.

mod body;
mod checks;
mod constant;
mod helpers;
mod native;
mod native_wait;
mod purpose;
mod python;
mod script;
mod wait;

pub(crate) use self::{
    body::{EMPTY, UNCHECKED},
    checks::names_check,
    native_wait::{
        FIXED_WAIT, STEPS_TO_CHECK, ends_something, is_about_time, names_tests, only_reads,
    },
    purpose::only_has_to_finish,
};

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    ops::Range,
    path::Path,
};

use xfmt_syntax::Syntax;

use crate::{
    Finding, Message, Rule,
    code::{Code, word},
    place::Place,
    token::{Token, Tokens, close_within},
};

pub(crate) const SWITCHED_OFF: &str = "This code never runs. Delete it. Git keeps the old version.";
pub(crate) const TEST_ONLY: &str = "This makes the code act differently in a test, so no test covers what users run. Pass in what has to differ, such as a client or a setting.";
const LONGEST_CALL: usize = 4096;
const LONGEST_TEST: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    Python,
    Script,
    Rust,
    Cpp,
}

struct Reader<'a> {
    language: Language,
    source: &'a [u8],
    tokens: &'a [Token],
    findings: &'a mut Vec<Finding>,
    /// The functions of this file, and those that come from other test code.
    helpers: Option<HashSet<Code>>,
    /// Whether a test was found that never ends, so that its file can't be read as tests.
    is_broken: Cell<bool>,
    /// Whether each word checks something, by its code, for the words asked about so far.
    checks: RefCell<Vec<Option<bool>>>,
    /// Whether the file has a word for waiting.
    may_wait: bool,
}

pub(crate) fn check(
    path: &Path,
    syntax: &Syntax,
    source: &[u8],
    tokens: &Tokens,
    findings: &mut Vec<Finding>,
) {
    let language = match syntax.name {
        "Python" => Language::Python,
        "TypeScript" => Language::Script,
        "Rust" => Language::Rust,
        "C++" => Language::Cpp,
        _ => return,
    };
    let is_wanted = |code| matches!(code, word::EXPECT | word::ASSERT | word::TEST | word::IT);
    let may_test = language != Language::Script || tokens.interner.has_seen(is_wanted);
    if !may_test || (language != Language::Rust && !Place::of(path).holds_test_code) {
        return;
    }
    let may_wait = wait::WAITS.iter().any(|name| tokens.interner.knows(name));
    let tokens = &tokens.list;
    let mut reader = Reader {
        language,
        source,
        tokens,
        findings,
        helpers: None,
        is_broken: Cell::new(false),
        checks: RefCell::default(),
        may_wait,
    };
    match language {
        Language::Python => reader.python(path),
        Language::Script => reader.script(path),
        Language::Rust => reader.rust(),
        Language::Cpp => reader.cpp(),
    }
}

impl<'a> Reader<'a> {
    fn code(&self, index: usize) -> Code {
        self.tokens.get(index).map_or(Code::NONE, Token::code)
    }

    fn previous(&self, index: usize) -> Code {
        index.checked_sub(1).map_or(Code::NONE, |at| self.code(at))
    }

    fn text(&self, index: usize) -> &'a [u8] {
        self.tokens
            .get(index)
            .map_or(&b""[..], |token| token.text(self.source))
    }

    fn starts_line(&self, index: usize) -> bool {
        self.tokens.get(index).is_none_or(Token::starts_line)
    }

    fn close_of(&self, open: usize) -> Option<usize> {
        self.close_within(open, LONGEST_CALL)
    }

    /// The bracket that ends a test, unless the file has one that never ends.
    fn close_of_test(&self, open: usize) -> Option<usize> {
        if self.is_broken.get() {
            return None;
        }
        let close = self.close_within(open, LONGEST_TEST);
        self.is_broken.set(close.is_none());
        close
    }

    fn close_within(&self, open: usize, most: usize) -> Option<usize> {
        close_within(self.tokens, open, most)
    }

    /// Splits tokens at the commas that are not inside brackets.
    fn split(&self, tokens: Range<usize>) -> Vec<Range<usize>> {
        let mut parts = Vec::new();
        let mut depth = 0usize;
        let mut start = tokens.start;
        for index in tokens.clone() {
            let code = self.code(index);
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth = depth.saturating_sub(1);
            } else if code.is(b',') && depth == 0 {
                parts.push(start..index);
                start = index + 1;
            }
        }
        if start < tokens.end {
            parts.push(start..tokens.end);
        }
        parts
    }

    fn report(&mut self, rule: Rule, index: usize, message: impl Into<Message>) {
        let offset = self.tokens.get(index).map_or(0, Token::start);
        self.findings.push(Finding::new(rule, offset, message));
    }
}
