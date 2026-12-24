//! Takes the tests out of a file, to compare them with those of an earlier version.

mod native;
mod python;
mod script;

use std::{cell::Cell, ops::Range, path::Path};

use xfmt_syntax::{Span, Syntax};

use crate::{
    code::{Code, word},
    place::Place,
    summary::{Spot, Spots, name_hash, names_in},
    token::{Token, Tokens, close_within},
};

const STEPS_PER_TOKEN: usize = 64;
const LONGEST_HEADER: usize = 1000;
/// Stands for any sentence.
const PROSE: &[u8] = b"\"\"";
const WORDS_OF_PROSE: usize = 3;

/// Starts of names that check something.
const ASSERTIONS: &[&[u8]] = &[
    b"assert",
    b"check",
    b"debug_assert",
    b"expect",
    b"prop_assert",
    b"raises",
    b"require",
    b"verify",
    b"warns",
    b"xctassert",
    b"xctunwrap",
];
/// Methods that fail a test in Go.
const FAILURES: &[&[u8]] = &[
    b"Error", b"Errorf", b"Fail", b"FailNow", b"Fatal", b"Fatalf",
];

/// One test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// Its name, with those of the groups that it is in.
    pub name: String,
    pub spot: Spot,
    /// Whether its result never matters, whatever the platform.
    pub is_skipped: bool,
    /// The names, numbers and texts in it but its own name, as sorted hashes.
    pub words: Vec<u32>,
    /// The words of each statement that checks something.
    pub assertions: Vec<Vec<u32>>,
}

/// The tests of a file, and the words of everything else in it.
#[derive(Debug, Clone, Default)]
pub struct Cases {
    pub list: Vec<Case>,
    pub rest: Vec<u32>,
}

/// Whether a file is for tests, going by its path.
pub fn holds_tests(path: &Path) -> bool {
    Place::of(path).holds_test_code
}

/// Where a test is among the tokens.
struct Found {
    name: String,
    /// The token to report.
    at: usize,
    is_skipped: bool,
    /// All of it, with its marks.
    range: Range<usize>,
    /// Tokens that only name it.
    title: Range<usize>,
}

struct Reader<'a> {
    source: &'a [u8],
    tokens: &'a [Token],
    found: Vec<Found>,
    /// How many tokens the search for closing brackets may still read. None are left once a
    /// bracket never closes, as nothing after it can be told apart.
    steps: Cell<usize>,
}

impl Cases {
    pub fn read(syntax: &Syntax, source: &[u8], spans: &[Span]) -> Self {
        let mut tokens = Tokens::default();
        tokens.read(syntax, source, spans);
        let mut reader = Reader {
            source,
            tokens: &tokens.list,
            found: Vec::new(),
            steps: Cell::new(tokens.list.len().saturating_mul(STEPS_PER_TOKEN)),
        };
        match syntax.name {
            "Python" => reader.python(),
            "TypeScript" => reader.script(),
            "Go" => reader.go(),
            "Rust" => reader.rust(),
            "Swift" => reader.swift(),
            _ => {}
        }
        reader.finish(syntax)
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
        let token = self.tokens.get(index);
        token.map_or(b"", |token| token.text(self.source))
    }

    fn name(&self, index: usize) -> String {
        String::from_utf8_lossy(self.text(index)).into_owned()
    }

    fn starts_line(&self, index: usize) -> bool {
        self.tokens.get(index).is_none_or(Token::starts_line)
    }

    fn close_of(&self, open: usize) -> Option<usize> {
        let left = self.steps.get();
        let close = close_within(self.tokens, open, left);
        let read = close.map_or(left, |close| close - open);
        self.steps.set(left - read);
        close
    }

    /// The end of the block that opens after a header, such as the one of a function.
    fn end_of_block(&self, header: usize) -> Option<(usize, usize)> {
        let mut at = header;
        for _ in 0..LONGEST_HEADER {
            let code = self.code(at);
            if code.is(b'{') {
                return Some((at, self.close_of(at)?));
            }
            if code == Code::NONE || code.is_any(b";})") {
                return None;
            }
            at = if code.opens() { self.close_of(at)? } else { at } + 1;
        }
        None
    }

    /// Whether a statement right in a block is a call like this, and not behind a condition.
    fn has_statement(&self, block: Range<usize>, is_wanted: impl Fn(usize) -> bool) -> bool {
        let mut depth = 0usize;
        for at in block {
            let code = self.code(at);
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth = depth.saturating_sub(1);
            } else if depth == 0 && self.starts_line(at) && is_wanted(at) {
                return true;
            }
        }
        false
    }

    fn finish(self, syntax: &Syntax) -> Cases {
        let mut spots = Spots::new(self.source, Spot { line: 1, column: 1 });
        let mut cases = Cases::default();
        let mut rest = Vec::new();
        let mut end = 0;
        for found in &self.found {
            let start = found.range.start.max(end);
            self.add_words(end..start, &mut rest);
            end = found.range.end;
            let mut words = Vec::new();
            self.add_words(found.range.start..found.title.start, &mut words);
            self.add_words(found.title.end..found.range.end, &mut words);
            cases.list.push(Case {
                name: found.name.clone(),
                spot: spots.locate(self.tokens[found.at].start()),
                is_skipped: found.is_skipped,
                words: sorted(words),
                assertions: self.assertions(found.title.end..found.range.end, syntax),
            });
        }
        self.add_words(end..self.tokens.len(), &mut rest);
        cases.rest = sorted(rest);
        cases
    }

    fn add_words(&self, range: Range<usize>, words: &mut Vec<u32>) {
        for at in range {
            let code = self.code(at);
            let text = self.text(at);
            if code.is_string() {
                if is_prose(text) {
                    words.push(name_hash(PROSE));
                    continue;
                }
                words.extend(names_in(text).map(name_hash));
                let digits = text.split(|byte| !byte.is_ascii_digit());
                words.extend(digits.filter(|part| !part.is_empty()).map(name_hash));
            } else if code == Code::NUMBER || (code.is_word() && !code.is_listed()) {
                words.push(name_hash(text));
            }
        }
    }

    fn assertions(&self, range: Range<usize>, syntax: &Syntax) -> Vec<Vec<u32>> {
        let mut assertions = Vec::new();
        let mut at = range.start;
        while at < range.end {
            let Some(end) = self.end_of_assertion(at, syntax) else {
                at += 1;
                continue;
            };
            let end = end.min(range.end);
            let mut words = Vec::new();
            self.add_words(at..end, &mut words);
            assertions.push(sorted(words));
            at = end.max(at + 1);
        }
        assertions
    }

    /// Where a check that starts here ends.
    fn end_of_assertion(&self, at: usize, syntax: &Syntax) -> Option<usize> {
        let code = self.code(at);
        if !code.is_word() {
            return None;
        }
        if syntax.name == "Python" && code == word::ASSERT {
            return Some(self.end_of_line(at));
        }
        let is_failure = syntax.name == "Go"
            && FAILURES.contains(&self.text(at))
            && self.previous(at).is(b'.')
            && self.text(at - 2).len() <= 2;
        if !is_failure && !self.names_assertion(at) {
            return None;
        }
        let mut open = at + 1;
        while self.code(open).is_any(b".!") {
            open += if self.code(open).is(b'!') { 1 } else { 2 };
        }
        if !self.code(open).is_any(b"([{") {
            return None;
        }
        let mut end = self.close_of(open)? + 1;
        while self.code(end).is(b'.') && self.code(end + 1).is_word() {
            end += 2;
            if self.code(end).is(b'(') {
                end = self.close_of(end)? + 1;
            }
        }
        Some(end)
    }

    fn names_assertion(&self, at: usize) -> bool {
        let name = self.text(at).to_ascii_lowercase();
        let is_awaited_later = name.starts_with(b"expectation");
        !is_awaited_later && ASSERTIONS.iter().any(|start| name.starts_with(start))
    }

    fn end_of_line(&self, start: usize) -> usize {
        let mut depth = usize::from(self.code(start).opens());
        let mut at = start + 1;
        while at < self.tokens.len() && (depth > 0 || !self.starts_line(at)) {
            let code = self.code(at);
            depth += usize::from(code.opens());
            depth = depth.saturating_sub(usize::from(code.closes()));
            at += 1;
        }
        at
    }

    /// The text of a string without its quotes, or the source of another title.
    fn title(&self, range: Range<usize>) -> String {
        let texts: Vec<_> = range.clone().map(|at| self.name(at)).collect();
        match texts.as_slice() {
            [text] if self.code(range.start).is_string() => {
                let quotes = ['"', '\'', '`'];
                text.trim_matches(quotes).to_owned()
            }
            texts => texts.concat(),
        }
    }
}

/// Whether a text is a sentence, which can change without a change of what a test does.
fn is_prose(text: &[u8]) -> bool {
    let is_line = !text.contains(&b'\n');
    is_line && text.iter().filter(|&&byte| byte == b' ').count() >= WORDS_OF_PROSE
}

fn sorted(mut words: Vec<u32>) -> Vec<u32> {
    words.sort_unstable();
    words.dedup();
    words
}
