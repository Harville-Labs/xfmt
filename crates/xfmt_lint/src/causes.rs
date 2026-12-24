//! Finds errors that take the place of a caught one and say nothing about it.

use std::path::Path;

use xfmt_syntax::Syntax;

use crate::{
    Finding, Rule,
    code::{Code, word},
    hidden::Handler,
    place::Place,
    token::close_within,
};

const JAVA: &str = "This drops the caught exception, so the log never shows what went wrong. Pass it on as the cause: `throw new IOException(\"read config\", e)`.";
const CPP: &str = "This drops the caught exception, so nobody learns what went wrong. Add `e.what()` to the message, or use `std::throw_with_nested`.";
const LONGEST_HEADER: usize = 32;
const LONGEST_BODY: usize = 1024;

/// Members of an exception that hold the one behind it.
const CAUSES: &[&[u8]] = &[
    b"cause",
    b"getCause",
    b"InnerException",
    b"getTargetException",
    b"targetException",
];

pub(crate) fn check(path: &Path, syntax: &Syntax, handler: &Handler) -> Option<Finding> {
    let is_cpp = syntax.name == "C++";
    let mut header = handler.at + 1..handler.at + LONGEST_HEADER;
    let open = header.find(|&index| handler.code(index).is(b'{'))?;
    let close = close_within(handler.tokens, open, LONGEST_BODY)?;
    let throw = (open + 1..close).find(|&index| {
        let first = index + 1 + usize::from(handler.code(index + 1) == word::NEW);
        handler.code(index) == word::THROW && calls(handler, first)
    })?;
    let name = caught(handler, open, syntax.name == "Kotlin");
    if is_cpp && name.is_none() && handler.code(handler.at + 2).is(b'.') {
        return None;
    }
    let is_kept = name.is_some_and(|name| {
        (open + 1..close).any(|index| {
            let is_named = handler.code(index) == name && !handler.code(index - 1).is(b'.');
            let member = handler.tokens.get(index + 2);
            let holds_cause =
                || member.is_some_and(|member| CAUSES.contains(&member.text(handler.source)));
            is_named && (is_cpp || !handler.code(index + 1).is(b'.') || holds_cause())
        })
    });
    if is_kept || Place::of(path).holds_test_code {
        return None;
    }
    let message = if is_cpp { CPP } else { JAVA };
    let offset = handler.tokens[throw].start();
    Some(Finding::new(Rule::LostCause, offset, message))
}

/// Whether this is `Name(` or `a.b.Name(`, which makes a new exception.
fn calls(handler: &Handler, first: usize) -> bool {
    let mut at = first;
    while handler.code(at).is_word() && handler.code(at + 1).is_any(b".:") {
        at += 2;
        at += usize::from(handler.code(at).is(b':'));
    }
    handler.code(at).is_word() && handler.code(at + 1).is_any(b"({<")
}

/// The name of the caught exception, if it has one.
fn caught(handler: &Handler, open: usize, is_kotlin: bool) -> Option<Code> {
    let start = handler.at + 2;
    if is_kotlin {
        let words = start..open;
        let colon = words.into_iter().find(|&at| handler.code(at).is(b':'))?;
        return Some(handler.code(colon - 1));
    }
    let close = (start..open).find(|&at| handler.code(at).is(b')'))?;
    let name = handler.code(close - 1);
    let before = handler.code(close - 2);
    let has_type = close > start + 1 && (before.is_word() || before.is_any(b"&*>"));
    (name.is_word() && has_type && before != word::CONST).then_some(name)
}
