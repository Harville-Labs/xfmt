mod call;
mod evaluate;
mod hash;
mod load;
mod markup;
mod native;
mod pieces;
mod python_hash;
mod random;
mod script_hash;
mod script_shell;
mod secret;
mod shell;
mod sql;
mod tls;
mod value;

pub(crate) use hash::{WEAK_HASH, allow_breach_checks};
pub(crate) use markup::check_raw_tags;
pub(crate) use random::names_credential;
pub(crate) use sql::{follows_comparison, is_query, names_sql};

use std::cell::OnceCell;
use std::ops::Range;
use std::path::Path;

use xfmt_syntax::Syntax;

use crate::{
    Finding, Message, Rule,
    code::Code,
    place::Place,
    token::{Token, Tokens},
};

pub(crate) use secret::Secrets;

const LONGEST_CALL: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    Python,
    TypeScript,
    Rust,
    C,
}

struct Scan<'a> {
    language: Language,
    source: &'a [u8],
    tokens: &'a [Token],
    findings: &'a mut Vec<Finding>,
    /// The modules with which the file writes objects too, once a rule has asked.
    writers: Option<Vec<&'static [u8]>>,
    /// Whether the file takes names out of `hashlib`, once a rule has asked.
    imports_hashlib: Option<bool>,
    asks_about_breaches: OnceCell<bool>,
}

/// Reports calls that hand text to something that runs or trusts it. A test only does so with text
/// that it wrote itself.
pub(crate) fn check(
    path: &Path,
    syntax: &Syntax,
    source: &[u8],
    tokens: &Tokens,
    findings: &mut Vec<Finding>,
) {
    let language = match syntax.name {
        "Python" => Language::Python,
        "TypeScript" => Language::TypeScript,
        "Rust" => Language::Rust,
        "C" | "C++" => Language::C,
        _ => return,
    };
    if !tokens.interner.has_seen(Code::is_risky) {
        return;
    }
    let tokens = &tokens.list;
    let already_found = findings.len();
    let mut scan = Scan {
        language,
        source,
        tokens,
        findings,
        writers: None,
        imports_hashlib: None,
        asks_about_breaches: OnceCell::new(),
    };
    for (index, token) in tokens.iter().enumerate() {
        let code = token.code();
        if code.is_risky() {
            scan.word(index, code);
        }
    }
    if findings.len() > already_found && Place::of(path).holds_test_code {
        findings.truncate(already_found);
    }
}

impl<'a> Scan<'a> {
    fn word(&mut self, index: usize, code: Code) {
        self.check_shell(index, code);
        self.check_evaluation(index, code);
        self.check_sql(index, code);
        self.check_load(index, code);
        self.check_tls(index, code);
        self.check_markup(index, code);
        self.check_random(index, code);
        self.check_native_random(index, code);
        self.check_hash(index, code);
        self.check_python_hash(index, code);
        self.check_script_hash(index, code);
    }

    fn code(&self, index: usize) -> Code {
        self.tokens.get(index).map_or(Code::NONE, Token::code)
    }

    fn previous(&self, index: usize) -> Code {
        index
            .checked_sub(1)
            .map_or(Code::NONE, |previous| self.code(previous))
    }

    fn text(&self, index: usize) -> &'a [u8] {
        self.tokens
            .get(index)
            .map_or(&b""[..], |token| token.text(self.source))
    }

    fn bytes(&self, tokens: &Range<usize>) -> Range<usize> {
        let inside = self.tokens.get(tokens.clone()).unwrap_or_default();
        match (inside.first(), inside.last()) {
            (Some(first), Some(last)) => first.start()..last.end(),
            _ => 0..0,
        }
    }

    /// Whether the token is a member of a module with one of these names.
    fn is_in(&self, index: usize, modules: &[&[u8]]) -> bool {
        index > 1
            && self.code(index - 1).is(b'.')
            && !self.previous(index - 2).is(b'.')
            && modules.contains(&self.text(index - 2))
    }

    fn close_of(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        let end = self.tokens.len().min(open + LONGEST_CALL);
        for index in open..end {
            let code = self.code(index);
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
        }
        None
    }

    /// The bracket that the token is directly inside of.
    fn enclosing(&self, index: usize) -> Option<usize> {
        let mut depth = 0usize;
        for at in (index.saturating_sub(LONGEST_CALL)..index).rev() {
            let code = self.code(at);
            if code.closes() {
                depth += 1;
            } else if code.opens() {
                if depth == 0 {
                    return Some(at);
                }
                depth -= 1;
            }
        }
        None
    }

    fn report(&mut self, rule: Rule, index: usize, message: impl Into<Message>) {
        let offset = self.tokens.get(index).map_or(0, Token::start);
        let is_known = self
            .findings
            .iter()
            .rev()
            .take(4)
            .any(|finding| finding.rule == rule && finding.offset == offset);
        if !is_known {
            self.findings.push(Finding::new(rule, offset, message));
        }
    }
}
