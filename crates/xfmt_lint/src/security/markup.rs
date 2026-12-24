use std::{ops::Range, path::Path, sync::LazyLock};

use memchr::memmem;
use xfmt_syntax::Framework;

use crate::{
    Finding, Rule,
    code::{Code, word},
    place::Place,
};

use super::{LONGEST_CALL, Language, Scan, pieces::Piece};

const HTML: &str = "This puts a value into the page as HTML, so the value can add a script. Set `textContent`, or clean the HTML first with `DOMPurify.sanitize(...)`.";
const TAG: &str = "This puts a value into the page as HTML, so the value can add a script. Write `{value}`, or clean the HTML first with `DOMPurify.sanitize(...)`.";
const ATTRIBUTE: &str = "This puts a value into the page as HTML, so the value can add a script. Write `{{ value }}`, or clean the HTML first with `DOMPurify.sanitize(...)`.";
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
/// Properties that hold text or HTML, so that their name alone is only a guess.
const BODIES: &[&[u8]] = &[b"body", b"content"];
/// Parts of names that say that a value is HTML, or was made safe.
const MARKUP: &[&[u8]] = &[
    b"html",
    b"content",
    b"svg",
    b"markup",
    b"icon",
    b"css",
    b"style",
    b"template",
    b"sanit",
    b"safe",
    b"clean",
    b"escaped",
    b"purif",
    b"null",
    b"undefined",
];
const SVELTE_TAG: &[u8] = b"{@html ";
const VUE_ATTRIBUTE: &[u8] = b"v-html=\"";
static SVELTE_TAGS: LazyLock<memmem::Finder> = LazyLock::new(|| memmem::Finder::new(SVELTE_TAG));
static VUE_ATTRIBUTES: LazyLock<memmem::Finder> =
    LazyLock::new(|| memmem::Finder::new(VUE_ATTRIBUTE));
const INPUTS: &[&[u8]] = &[b"input", b"target", b"textarea", b"field"];

impl Scan<'_> {
    pub(super) fn check_markup(&mut self, index: usize, code: Code) {
        if self.language != Language::TypeScript {
            return;
        }
        let is_unattached = || index > 1 && self.text(index - 2).ends_with(b"template");
        let markup = match code {
            word::INNER_HTML | word::OUTER_HTML if self.previous(index).is(b'.') => {
                let is_update = self.code(index + 1) == Code::UPDATE;
                if is_unattached() || (!is_update && !self.code(index + 1).is(b'=')) {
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

    fn is_open_markup(&self, given: &Range<usize>) -> bool {
        let is_name = given.len() == 1 && self.code(given.start).is_word();
        let markup = if is_name {
            let name = self.text(given.start);
            self.assigned(given.start, name)
        } else {
            Some(given.clone())
        };
        let Some(markup) = markup else {
            let name = self.text(given.start);
            return is_plain_text(name) || !names_markup(name);
        };
        if is_plain_text(&self.source[self.bytes(&markup)]) {
            return true;
        }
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

/// Checks `{@html a.b}` in the markup of a Svelte component, or `v-html="a.b"` in that of a Vue
/// component, outside its scripts.
pub(crate) fn check_raw_tags(
    path: &Path,
    framework: Framework,
    source: &[u8],
    scripts: &[Range<usize>],
    findings: &mut Vec<Finding>,
) {
    let (tags, close, message) = match framework {
        Framework::Svelte => (&SVELTE_TAGS, b'}', TAG),
        Framework::Vue => (&VUE_ATTRIBUTES, b'"', ATTRIBUTE),
    };
    for start in tags.find_iter(source) {
        let inner = &source[start + tags.needle().len()..];
        let length = inner
            .iter()
            .take(LONGEST_PATH)
            .position(|&byte| byte == close);
        let Some(value) = length.map(|length| &inner[..length]) else {
            continue;
        };
        let is_script = scripts.iter().any(|script| script.contains(&start));
        let is_open = !is_script && value.contains(&b'.') && is_plain_text(value);
        if is_open && !Place::of(path).holds_test_code {
            findings.push(Finding::new(Rule::RawHtml, start, message));
        }
    }
}

/// Whether an expression is only a name or a property that people write text into.
fn is_plain_text(expression: &[u8]) -> bool {
    let expression = expression.trim_ascii();
    let last = expression.rsplit(|&byte| byte == b'.').next();
    let last = last.unwrap_or_default();
    is_text(expression)
        || TEXT.contains(&expression)
        || (is_path(expression) && expression.contains(&b'.') && BODIES.contains(&last))
}

/// Whether a name says that it holds HTML, or a text that the code itself fixes.
fn names_markup(name: &[u8]) -> bool {
    let is_constant = !name.iter().any(u8::is_ascii_lowercase);
    let name = name.to_ascii_lowercase();
    is_constant
        || MARKUP
            .iter()
            .any(|part| memmem::find(&name, part).is_some())
}

fn is_path(expression: &[u8]) -> bool {
    expression.iter().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | b'.' | b'?' | b'!')
    })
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
    let mut parts = expression.rsplit(|&byte| byte == b'.');
    let last = parts.next().unwrap_or_default();
    let Some(owner) = parts.next() else {
        return false;
    };
    let owner = owner.to_ascii_lowercase();
    let is_input = last == b"value" && INPUTS.iter().any(|name| owner.ends_with(name));
    let is_address = owner == b"location" && matches!(last, b"hash" | b"search" | b"href");
    is_path(expression) && (is_input || is_address || TEXT.contains(&last))
}
