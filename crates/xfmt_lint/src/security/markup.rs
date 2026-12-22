use std::ops::Range;

use memchr::memmem;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{LONGEST_CALL, Language, Scan, pieces::Piece};

const HTML: &str = "This puts a value into the page as HTML, so the value can add a script. Set `textContent`, or clean the HTML first with `DOMPurify.sanitize(...)`.";
const LONGEST_PATH: usize = 128;
const TEXT: &[&[u8]] = &[
    b"name",
    b"title",
    b"message",
    b"email",
    b"description",
    b"text",
    b"username",
    b"comment",
    b"subject",
    b"bio",
];
const INPUTS: &[&[u8]] = &[b"input", b"target", b"textarea", b"field"];

impl Scan<'_> {
    pub(super) fn check_markup(&mut self, index: usize, code: Code) {
        if self.language != Language::TypeScript {
            return;
        }
        let markup = match code {
            word::INNER_HTML | word::OUTER_HTML if self.previous(index).is(b'.') => {
                let is_update = self.code(index + 1) == Code::UPDATE;
                if !is_update && !self.code(index + 1).is(b'=') {
                    return;
                }
                self.assigned_value(index + 2)
            }
            word::DANGEROUS_HTML if self.code(index + 1).is(b':') => self.assigned_value(index + 2),
            word::WRITE | word::WRITELN if self.is_in(index, &[b"document"]) => {
                match self.first_argument(index + 1) {
                    Some(argument) => argument,
                    None => return,
                }
            }
            word::INSERT_ADJACENT_HTML => match self.arguments(index + 1).pop() {
                Some(argument) => argument.value,
                None => return,
            },
            _ => return,
        };
        if self.is_open_markup(&markup) {
            self.report(Rule::RawHtml, index, HTML);
        }
    }

    fn assigned_value(&self, from: usize) -> Range<usize> {
        let mut depth = 0usize;
        let mut at = from;
        while let Some(token) = self.tokens.get(at)
            && at - from < LONGEST_CALL
        {
            let code = token.code();
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            } else if depth == 0
                && (code.is_any(b";,") || (token.starts_line() && at > from && code.is_word()))
            {
                break;
            }
            at += 1;
        }
        from..at
    }

    fn is_open_markup(&self, markup: &Range<usize>) -> bool {
        let is_name = markup.len() == 1 && self.code(markup.start).is_word();
        let markup = if is_name {
            let name = self.text(markup.start);
            self.assigned(markup.start, name)
        } else {
            Some(markup.clone())
        };
        let Some(markup) = markup else {
            return false;
        };
        let strings = markup.clone().filter(|&at| self.code(at).is_string());
        if !strings
            .clone()
            .any(|at| memchr::memchr(b'<', self.text(at)).is_some())
        {
            return false;
        }
        strings.clone().any(|at| splices_text(self.text(at)))
            || self.pieces(markup).is_some_and(|pieces| {
                pieces.iter().any(|piece| match piece {
                    Piece::Value(value) => is_text(&self.source[value.clone()]),
                    Piece::Text(_) => false,
                })
            })
    }
}

/// Whether a template, or a template inside it, holds a property that is text.
fn splices_text(template: &[u8]) -> bool {
    template.starts_with(b"`")
        && memmem::find_iter(template, b"${").any(|open| {
            let inner = &template[open + 2..];
            let length = inner
                .iter()
                .take(LONGEST_PATH)
                .position(|&byte| byte == b'}');
            length.is_some_and(|length| is_text(&inner[..length]))
        })
}

/// Whether an expression reads a property that people write text into, with nothing around it.
fn is_text(expression: &[u8]) -> bool {
    let expression = expression.trim_ascii();
    let is_path = expression.iter().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | b'.' | b'?' | b'!')
    });
    let mut parts = expression.rsplit(|&byte| byte == b'.');
    let last = parts.next().unwrap_or_default();
    let Some(owner) = parts.next() else {
        return false;
    };
    let owner = owner.to_ascii_lowercase();
    let is_input = last == b"value" && INPUTS.iter().any(|name| owner.ends_with(name));
    let is_address = owner == b"location" && matches!(last, b"hash" | b"search" | b"href");
    is_path && (is_input || is_address || TEXT.contains(&last))
}
