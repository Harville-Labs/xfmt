use std::ops::Range;

use crate::{code::Code, token::Token};

use super::{Language, Scan};

const MOST_ARGUMENTS: usize = 32;

/// One argument of a call, with the name before its `=` in Python.
pub(super) struct Argument {
    pub(super) name: Option<usize>,
    pub(super) value: Range<usize>,
}

impl Scan<'_> {
    /// The arguments of the call that opens here, or nothing when it is not a complete call.
    pub(super) fn arguments(&self, open: usize) -> Vec<Argument> {
        if !self.code(open).is_any(b"([") {
            return Vec::new();
        }
        let Some(close) = self.close_of(open) else {
            return Vec::new();
        };
        let mut arguments = Vec::new();
        for value in self.split(open + 1..close) {
            let is_named = self.language == Language::Python
                && self.code(value.start).is_word()
                && self.code(value.start + 1).is(b'=');
            arguments.push(if is_named {
                Argument {
                    name: Some(value.start),
                    value: value.start + 2..value.end,
                }
            } else {
                Argument { name: None, value }
            });
        }
        arguments
    }

    /// Splits tokens at the commas that are not inside brackets.
    pub(super) fn split(&self, tokens: Range<usize>) -> Vec<Range<usize>> {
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
                if parts.len() == MOST_ARGUMENTS {
                    return parts;
                }
            }
        }
        if start < tokens.end {
            parts.push(start..tokens.end);
        }
        parts
    }

    pub(super) fn first_argument(&self, open: usize) -> Option<Range<usize>> {
        self.arguments(open)
            .into_iter()
            .next()
            .filter(|argument| argument.name.is_none() && !argument.value.is_empty())
            .map(|argument| argument.value)
    }

    /// The content of a string, when the token is one whole string.
    pub(super) fn literal(&self, index: usize) -> Option<&[u8]> {
        let is_whole = matches!(
            self.code(index),
            Code::STRING | Code::F_STRING_WITHOUT_PLACEHOLDERS
        );
        is_whole.then(|| &self.source[self.content(index)])
    }

    /// The place of a string's text, without its prefix and quotes.
    pub(super) fn content(&self, index: usize) -> Range<usize> {
        let text = self.text(index);
        let is_quote = |byte: &u8| matches!(byte, b'"' | b'\'' | b'`');
        let mut inner = 0..text.len();
        if self.previous(index) != Code::PLACEHOLDER_CLOSE {
            let open = text.iter().position(is_quote).unwrap_or_default();
            inner.start = open + quotes(text[open..].iter());
        }
        if self.code(index + 1) != Code::PLACEHOLDER_OPEN {
            let hashes = text.iter().rev().take_while(|&&byte| byte == b'#').count();
            inner.end -= hashes + quotes(text[..text.len() - hashes].iter().rev());
        }
        let offset = self.tokens.get(index).map_or(0, Token::start);
        offset + inner.start..offset + inner.end.max(inner.start)
    }
}

/// How many quotes in a row delimit a string: three for a long one, or one.
fn quotes<'a>(mut text: impl Iterator<Item = &'a u8>) -> usize {
    match (text.next(), text.next(), text.next()) {
        (Some(first), Some(second), Some(third)) if first == second && second == third => 3,
        (Some(_), ..) => 1,
        _ => 0,
    }
}
