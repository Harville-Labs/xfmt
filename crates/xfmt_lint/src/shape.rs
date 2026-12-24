use std::path::Path;

use memchr::memmem;
use xfmt_syntax::Syntax;

use crate::{
    Finding, Rule, causes,
    code::{Code, word},
    fallback,
    hidden::Handler,
    token::{Token, Tokens},
};

const SWALLOWED: &str =
    "This hides the error. Handle the case you expect, or let the error propagate.";
const PLACEHOLDER: &str = "Implement this now, or delete the code path that reaches it.";
const CONFLICT: &str = "Resolve this merge conflict.";

const LESS_THAN: Code = Code::symbol(b'<');

/// Whether a merge may have left its markers behind.
pub(crate) fn may_have_conflict(source: &[u8]) -> bool {
    memmem::find(source, b"<<<<<<< ").is_some()
}

pub(crate) fn check(
    path: &Path,
    syntax: &Syntax,
    source: &[u8],
    tokens: &Tokens,
    findings: &mut Vec<Finding>,
) {
    let is_wanted = |word| matches!(word, word::EXCEPT | word::CATCH | word::THROW);
    if !tokens.interner.has_seen(is_wanted) && !may_have_conflict(source) {
        return;
    }
    let tokens = &tokens.list;
    let is_python = syntax.name == "Python";
    let has_typed_catch = matches!(syntax.name, "Java" | "Kotlin" | "C#");
    let has_catch = has_typed_catch || matches!(syntax.name, "TypeScript" | "C++");
    for (index, token) in tokens.iter().enumerate() {
        let rest = &tokens[index..];
        match token.code() {
            word::EXCEPT
                if is_python
                    && (swallows_in_python(source, rest)
                        || Handler::new(source, tokens, true, index).hides_the_error()) =>
            {
                push(findings, Rule::SwallowedError, token.start(), SWALLOWED);
            }
            word::CATCH
                if has_catch
                    && (swallows_in_braces(source, rest)
                        || (has_typed_catch
                            && Handler::new(source, tokens, false, index).hides_the_error())) =>
            {
                push(findings, Rule::SwallowedError, token.start(), SWALLOWED);
            }
            word::EXCEPT if is_python => {
                let handler = Handler::new(source, tokens, true, index);
                findings.extend(fallback::check(&handler));
            }
            word::CATCH if has_catch => {
                let handler = Handler::new(source, tokens, false, index);
                if syntax.name != "C++" {
                    findings.extend(fallback::check(&handler));
                }
                if syntax.name != "TypeScript" {
                    findings.extend(causes::check(path, syntax, &handler));
                }
            }
            word::THROW if has_catch && throws_not_implemented(source, rest) => {
                push(findings, Rule::Placeholder, token.start(), PLACEHOLDER);
            }
            LESS_THAN
                if token.starts_line()
                    && token.indent(source) == 0
                    && source[token.start()..].starts_with(b"<<<<<<< ") =>
            {
                push(findings, Rule::MergeConflict, token.start(), CONFLICT);
            }
            _ => {}
        }
    }
}

fn swallows_in_python(source: &[u8], tokens: &[Token]) -> bool {
    let caught = tokens.get(1).map_or(&b""[..], |token| token.text(source));
    if !matches!(caught, b":" | b"Exception" | b"BaseException") {
        return false;
    }
    let colon = tokens
        .iter()
        .take(6)
        .position(|token| token.text(source) == b":");
    colon
        .and_then(|colon| tokens.get(colon + 1))
        .is_some_and(|body| body.text(source) == b"pass")
}

fn swallows_in_braces(source: &[u8], tokens: &[Token]) -> bool {
    let Some(open) = tokens
        .iter()
        .take(16)
        .position(|token| token.text(source) == b"{")
    else {
        return false;
    };
    tokens
        .get(open + 1)
        .is_some_and(|token| token.text(source) == b"}")
}

fn throws_not_implemented(source: &[u8], tokens: &[Token]) -> bool {
    tokens.iter().take(6).any(|token| {
        let text = token.text(source).to_ascii_lowercase();
        let inner = text.get(1..).unwrap_or_default();
        inner.starts_with(b"not implemented") || inner.starts_with(b"not yet implemented")
    })
}

fn push(findings: &mut Vec<Finding>, rule: Rule, offset: usize, message: &'static str) {
    findings.push(Finding::new(rule, offset, message));
}
