use std::path::Path;

use crate::{Finding, Rule, code::Code, token::Token};

const EVERY_ROW: &str =
    "This changes every row. Add a `WHERE`. If every row is meant, say so with `WHERE true`.";
const LONGEST_STATEMENT: usize = 4096;
const LONGEST_TARGET: usize = 16;

/// Words in the path of a file that runs once, or against data that nobody needs.
const ONE_TIME: &[&str] = &[
    "test",
    "tests",
    "testdata",
    "spec",
    "e2e",
    "fixture",
    "fixtures",
    "seed",
    "seeds",
    "demo",
    "migration",
    "migrations",
    "migrate",
    "upgrade",
    "downgrade",
    "rollback",
    "backfill",
    "reset",
    "cleanup",
];

/// Words that may stand right before a statement.
const BEFORE: &[&str] = &["begin", "then", "else", "loop", "as", "atomic"];

struct Reader<'a> {
    source: &'a [u8],
    tokens: &'a [Token],
}

pub(super) fn check(path: &Path, source: &[u8], tokens: &[Token], findings: &mut Vec<Finding>) {
    if runs_once(path) {
        return;
    }
    let reader = Reader { source, tokens };
    for (at, token) in tokens.iter().enumerate() {
        if reader.changes_every_row(at) {
            findings.push(Finding::new(Rule::MissingWhere, token.start(), EVERY_ROW));
        }
    }
}

fn runs_once(path: &Path) -> bool {
    let path = path.to_string_lossy().to_ascii_lowercase();
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let is_numbered = name
        .trim_start_matches('v')
        .starts_with(|first: char| first.is_ascii_digit());
    is_numbered
        || path
            .split(|letter: char| !letter.is_ascii_alphanumeric())
            .any(|word| ONE_TIME.contains(&word))
}

impl Reader<'_> {
    fn code(&self, at: usize) -> Code {
        self.tokens.get(at).map_or(Code::NONE, Token::code)
    }

    fn is(&self, at: usize, word: &str) -> bool {
        self.tokens.get(at).is_some_and(|token| {
            token
                .text(self.source)
                .eq_ignore_ascii_case(word.as_bytes())
        })
    }

    fn changes_every_row(&self, at: usize) -> bool {
        let is_delete = self.is(at, "delete") && self.is(at + 1, "from");
        let is_update = !is_delete && self.is(at, "update");
        if !(is_delete || is_update) || !self.starts_statement(at) {
            return false;
        }
        let target = at + 1 + usize::from(is_delete);
        let body = if is_delete {
            Some(target)
        } else {
            (target + 1..target + LONGEST_TARGET)
                .take_while(|&at| !self.code(at).is_any(b";()"))
                .find(|&at| self.is(at, "set"))
        };
        body.is_some_and(|body| !self.is_temporary(target) && self.has_no_condition(body))
    }

    fn starts_statement(&self, at: usize) -> bool {
        let Some(before) = at.checked_sub(1) else {
            return true;
        };
        self.code(before).is_any(b";()$")
            || self.tokens[before].text(self.source).ends_with(b"$")
            || BEFORE.iter().any(|word| self.is(before, word))
    }

    fn is_temporary(&self, target: usize) -> bool {
        let name = self
            .tokens
            .get(target)
            .map_or(&b""[..], |token| token.text(self.source))
            .to_ascii_lowercase();
        let parts = [&b"tmp"[..], b"temp", b"pg_temp", b"staging", b"#", b"@"];
        parts.iter().any(|part| name.starts_with(part))
    }

    /// Whether a statement ends without anything that picks its rows.
    fn has_no_condition(&self, start: usize) -> bool {
        let mut depth = 0usize;
        for at in start..start + LONGEST_STATEMENT {
            let code = self.code(at);
            let is_end = code == Code::NONE
                || code.is(b';')
                || code.is(b'$')
                || (code.closes() && depth == 0);
            if is_end {
                return true;
            }
            depth += usize::from(code.opens());
            depth -= usize::from(code.closes());
            let picks_rows = depth == 0
                && ["where", "limit", "join", "using"]
                    .iter()
                    .any(|word| self.is(at, word));
            if picks_rows {
                return false;
            }
        }
        false
    }
}
