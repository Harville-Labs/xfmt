//! Finds ways around a problem that leave the problem where it is.

mod boundary;
mod environment;
mod guesses;
mod modules;
mod retry;

use std::path::Path;

use xfmt_syntax::Syntax;

use crate::{
    Finding, Message, Rule,
    code::{Code, word},
    place::Place,
    project::Project,
    token::{Token, Tokens, close_within},
};

const LONGEST_CALL: usize = 4096;
const LONGEST_ARGUMENTS: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    Python,
    Script,
}

struct Reader<'a> {
    language: Language,
    path: &'a Path,
    source: &'a [u8],
    tokens: &'a [Token],
    findings: &'a mut Vec<Finding>,
}

/// Which checks a file has the words for.
#[derive(Default)]
struct Wanted {
    environment: bool,
    warnings: bool,
    boundary: bool,
    retry: bool,
    guesses: bool,
}

impl Wanted {
    fn in_python(tokens: &Tokens) -> Self {
        let knows = |names: &[&[u8]]| names.iter().any(|name| tokens.interner.knows(name));
        Self {
            environment: knows(&[b"environ", b"getenv", b"modules"]),
            warnings: knows(&[b"filterwarnings", b"simplefilter"]),
            boundary: knows(&[b"cast"]) && knows(&[b"Any"]),
            retry: knows(&[b"while"]) && knows(&[b"except"]),
            guesses: knows(&[b"getattr"]),
        }
    }

    fn in_script(tokens: &Tokens) -> Self {
        let knows = |names: &[&[u8]]| names.iter().any(|name| tokens.interner.knows(name));
        Self {
            environment: knows(&[b"env"]),
            warnings: false,
            boundary: knows(&[b"JSON", b"json"]) && knows(&[b"as"]),
            retry: knows(&[b"while", b"for"]) && knows(&[b"catch"]),
            guesses: false,
        }
    }
}

pub(crate) fn check(
    path: &Path,
    syntax: &Syntax,
    source: &[u8],
    tokens: &Tokens,
    project: &mut Project,
    findings: &mut Vec<Finding>,
) {
    let (language, wanted) = match syntax.name {
        "Python" => (Language::Python, Wanted::in_python(tokens)),
        "TypeScript" => (Language::Script, Wanted::in_script(tokens)),
        _ => return,
    };
    let already_found = findings.len();
    let mut reader = Reader {
        language,
        path,
        source,
        tokens: &tokens.list,
        findings,
    };
    if wanted.environment {
        reader.check_environment();
    }
    if wanted.warnings {
        reader.check_warnings();
    }
    if wanted.boundary {
        reader.check_boundaries();
    }
    if wanted.retry {
        reader.check_retries();
    }
    if wanted.guesses {
        reader.check_guesses();
    }
    if language == Language::Python {
        reader.check_module_lines(project);
    }
    if findings.len() > already_found && Place::of(path).holds_test_code {
        findings.truncate(already_found);
    }
}

impl<'a> Reader<'a> {
    fn code(&self, index: usize) -> Code {
        self.tokens.get(index).map_or(Code::NONE, Token::code)
    }

    fn text(&self, index: usize) -> &'a [u8] {
        self.tokens
            .get(index)
            .map_or(&b""[..], |token| token.text(self.source))
    }

    /// Whether these tokens come one after the other. An empty text stands for any string.
    fn reads(&self, from: usize, wanted: &[&str]) -> bool {
        wanted.iter().enumerate().all(|(offset, text)| {
            if text.is_empty() {
                self.code(from + offset) == Code::STRING
            } else {
                self.text(from + offset) == text.as_bytes()
            }
        })
    }

    /// What a string without placeholders says.
    fn quoted(&self, index: usize) -> &'a [u8] {
        let text = self.text(index);
        let is_plain = self.code(index) == Code::STRING && text.len() > 1;
        if is_plain {
            &text[1..text.len() - 1]
        } else {
            b""
        }
    }

    fn starts_line(&self, index: usize) -> bool {
        self.tokens.get(index).is_none_or(Token::starts_line)
    }

    fn is_member(&self, index: usize) -> bool {
        index > 0 && self.code(index - 1).is(b'.')
    }

    fn close_of(&self, open: usize) -> Option<usize> {
        close_within(self.tokens, open, LONGEST_CALL)
    }

    /// The bracket that a closing one belongs to.
    fn open_of(&self, close: usize) -> Option<usize> {
        let mut depth = 0usize;
        for index in (close.saturating_sub(LONGEST_ARGUMENTS)..=close).rev() {
            depth += usize::from(self.code(index).closes());
            depth = depth.checked_sub(usize::from(self.code(index).opens()))?;
            if depth == 0 {
                return Some(index);
            }
        }
        None
    }

    /// The token after a line of Python and those that it goes on in.
    fn line_end(&self, from: usize) -> usize {
        let mut depth = 0usize;
        let mut index = from;
        while index < self.tokens.len() {
            if index > from && depth == 0 && self.starts_line(index) {
                break;
            }
            depth += usize::from(self.code(index).opens());
            depth = depth.saturating_sub(usize::from(self.code(index).closes()));
            index += 1;
        }
        index
    }

    /// The token after a block of Python whose first line starts at `header`.
    fn block_end(&self, header: usize) -> usize {
        let indent = self.tokens[header].indent(self.source);
        let mut index = self.line_end(header);
        while index < self.tokens.len() && self.tokens[index].indent(self.source) > indent {
            index = self.line_end(index);
        }
        index
    }

    fn report(&mut self, rule: Rule, index: usize, message: impl Into<Message>) {
        let offset = self.tokens.get(index).map_or(0, Token::start);
        self.findings.push(Finding::new(rule, offset, message));
    }

    fn is_not(&self, index: usize) -> bool {
        self.code(index) == word::NOT
    }
}
