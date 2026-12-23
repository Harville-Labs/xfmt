//! Finds errors that are caught and replaced by an empty value, with nothing said about it.

use std::ops::Range;

use memchr::memmem;

use crate::{
    code::{Code, word},
    token::Token,
};

const LONGEST_HEADER: usize = 16;
const LONGEST_FALLBACK: usize = 12;
const LONGEST_TRY: usize = 512;

/// A `try` with fewer statements asks one question, and an empty value can be its answer.
const FEWEST_STATEMENTS: usize = 4;

pub(crate) struct Handler<'a> {
    pub(crate) source: &'a [u8],
    pub(crate) tokens: &'a [Token],
    pub(crate) is_python: bool,
    pub(crate) at: usize,
}

impl<'a> Handler<'a> {
    /// Reads the handler whose `except` or `catch` is at `at`.
    pub(crate) fn new(source: &'a [u8], tokens: &'a [Token], is_python: bool, at: usize) -> Self {
        Self {
            source,
            tokens,
            is_python,
            at,
        }
    }

    /// Whether the handler drops every error and goes on as if nothing had happened.
    pub(crate) fn hides_the_error(&self) -> bool {
        let Some(body) = self.body() else {
            return false;
        };
        if body.is_empty() || !self.catches_all(body.start) {
            return false;
        }
        let skips = self.code(body.start) == word::CONTINUE
            && body.clone().skip(1).all(|index| self.code(index).is(b';'));
        if !skips && !self.is_empty_value(body.clone()) {
            return false;
        }
        !self.is_explained(&body) && ((skips && self.is_python) || self.guards_much())
    }

    pub(crate) fn code(&self, index: usize) -> Code {
        self.tokens.get(index).map_or(Code::NONE, Token::code)
    }

    pub(crate) fn starts_line(&self, index: usize) -> bool {
        self.tokens.get(index).is_none_or(Token::starts_line)
    }

    /// The tokens of the body, when it is short enough to be a single small statement.
    fn body(&self) -> Option<Range<usize>> {
        let opener = if self.is_python { b':' } else { b'{' };
        let mut header = self.at + 1..self.at + LONGEST_HEADER;
        let start = header.find(|&index| self.code(index).is(opener))? + 1;
        let mut ends = start..=start + LONGEST_FALLBACK;
        let end = if self.is_python {
            let first = self.tokens.get(start)?;
            let end = ends.find(|&index| index > start && self.starts_line(index))?;
            let indent = self.tokens[self.at].indent(self.source);
            let goes_on = first.starts_line()
                && self
                    .tokens
                    .get(end)
                    .is_some_and(|next| next.indent(self.source) > indent);
            if goes_on {
                return None;
            }
            end
        } else {
            let mut depth = 0usize;
            ends.find(|&index| {
                let code = self.code(index);
                let is_end = depth == 0 && code.is(b'}');
                depth += usize::from(code.is(b'{'));
                depth = depth.saturating_sub(usize::from(code.is(b'}')));
                is_end
            })?
        };
        Some(start..end)
    }

    pub(crate) fn catches_all(&self, body: usize) -> bool {
        let types = self.at + 1..body - 1;
        if types.is_empty() {
            return true;
        }
        let mut names = types.filter_map(|index| {
            let token = self.tokens.get(index)?;
            token.code().is_word().then(|| token.text(self.source))
        });
        if self.is_python {
            return names.any(|name| matches!(name, b"Exception" | b"BaseException"));
        }
        let names: Vec<&[u8]> = names.collect();
        let is_filtered = names.contains(&&b"when"[..]);
        let is_untyped = names.len() < 2 && !self.code(self.at + 2).is(b'&');
        let is_broad = names
            .iter()
            .any(|name| matches!(*name, b"Exception" | b"Throwable" | b"unknown" | b"any"));
        !is_filtered && (is_untyped || is_broad)
    }

    /// Whether the body only returns or assigns an empty value.
    fn is_empty_value(&self, body: Range<usize>) -> bool {
        let body = body.start..body.end - usize::from(self.code(body.end - 1).is(b';'));
        let assigned = body.clone().find(|&index| self.code(index).is(b'='));
        let value = if self.code(body.start) == word::RETURN {
            body.start + 1..body.end
        } else if let Some(equals) = assigned {
            equals + 1..body.end
        } else {
            return false;
        };
        value.into_iter().all(|index| {
            let token = &self.tokens[index];
            let code = token.code();
            let is_empty_text = code == Code::STRING && token.end() - token.start() == 2;
            code.is_any(b"[](){},-")
                || is_empty_text
                || matches!(
                    code,
                    word::NONE | word::NULL | word::UNDEFINED | word::NULLPTR
                )
                || matches!(token.text(self.source), b"0" | b"1" | b"0.0" | b"emptyList")
        })
    }

    /// Whether a comment says why the error doesn't matter.
    pub(crate) fn is_explained(&self, body: &Range<usize>) -> bool {
        let start = self.tokens[self.at].start();
        let end = self.tokens[body.end - 1].end();
        let line = memchr::memchr(b'\n', &self.source[end..]).unwrap_or(0);
        let end = self
            .tokens
            .get(body.end)
            .map_or(end + line, |next| next.start().max(end));
        let handler = &self.source[start..end];
        if self.is_python {
            memchr::memchr(b'#', handler).is_some()
        } else {
            memmem::find(handler, b"//").is_some() || memmem::find(handler, b"/*").is_some()
        }
    }

    /// Whether the `try` holds several statements, and is no question about an optional import.
    fn guards_much(&self) -> bool {
        let start = self.at.saturating_sub(LONGEST_TRY);
        let indent = self.tokens[self.at].indent(self.source);
        let mut brackets = 0usize;
        let mut blocks = 0usize;
        let mut statements = 0;
        for index in (start..self.at).rev() {
            let code = self.code(index);
            let is_brace = !self.is_python && code.is_any(b"{}");
            let depth = if is_brace { &mut blocks } else { &mut brackets };
            if code.closes() {
                *depth += 1;
            } else if code.opens() {
                *depth = depth.saturating_sub(1);
            }
            let ends_try = if self.is_python {
                code == word::TRY
                    && self.starts_line(index)
                    && self.tokens[index].indent(self.source) == indent
            } else {
                blocks == 0 && code.is(b'{')
            };
            if ends_try {
                break;
            }
            if code == word::IMPORT {
                return false;
            }
            let is_statement =
                brackets == 0 && self.starts_line(index) && !code.is_any(b")]}.?:,&|{");
            statements += usize::from(is_statement);
        }
        statements >= FEWEST_STATEMENTS
    }
}
