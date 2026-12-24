//! Finds errors that are logged as errors, and then replaced by an empty value.

use std::ops::Range;

use memchr::memmem;

use crate::{
    Finding, Rule,
    code::{Code, word},
    hidden::Handler,
};

const HIDDEN: &str = "This turns every error into an empty value, so the caller can't tell a failure from a real answer. Catch the error you expect, or let it propagate.";
const LONGEST_HEADER: usize = 16;
const LONGEST_BODY: usize = 256;
const LONGEST_FUNCTION: usize = 2048;
const LONGEST_QUESTION: usize = 64;

/// Calls that write down an error.
const LOGS: &[&[u8]] = &[
    b"error",
    b"exception",
    b"critical",
    b"fatal",
    b"severe",
    b"print",
    b"println",
    b"log",
    b"print_exc",
    b"printStackTrace",
    b"WriteLine",
    b"LogError",
    b"LogCritical",
    b"LogException",
    b"Error",
    b"e",
];
const EMPTY_CALLS: &[&[u8]] = &[
    b"emptyList",
    b"emptyMap",
    b"emptySet",
    b"Collections",
    b"Optional",
    b"empty",
    b"list",
    b"dict",
    b"set",
    b"tuple",
];
/// Words that open a block inside a function.
const BLOCKS: &[&[u8]] = &[
    b"if", b"elif", b"else", b"for", b"while", b"with", b"try", b"async", b"switch", b"case",
    b"do", b"match", b"using", b"@",
];
/// Parts of names of functions that promise no answer, or that only watch the program.
const MAY_FAIL: &[&[u8]] = &[
    b"safe",
    b"maybe",
    b"cache",
    b"optional",
    b"_log",
    b"log_",
    b"logg",
    b"capture",
    b"trace",
    b"span",
    b"metric",
    b"telemetry",
];

pub(crate) fn check(handler: &Handler) -> Option<Finding> {
    let header = handler.at + 1..handler.at + LONGEST_HEADER;
    let opener = if handler.is_python { b':' } else { b'{' };
    let start = header
        .into_iter()
        .find(|&index| handler.code(index).is(opener))?
        + 1;
    let value = after_logs(handler, start)?;
    let end = end_of_value(handler, value)?;
    let is_empty_for_any_error = is_empty(handler, value + 1..end)
        && handler.catches_all(start)
        && !handler.is_explained(&(start..end));
    if !is_empty_for_any_error {
        return None;
    }
    let function = function_of(handler);
    let is_hidden = !may_come_back_with_nothing(handler, function)
        && (handler.is_python || !only_parses(handler))
        && (!is_nothing(handler.code(value + 1)) || also_returns_nothing(handler, function, end));
    is_hidden.then(|| {
        Finding::new(
            Rule::HiddenFailure,
            handler.tokens[handler.at].start(),
            HIDDEN,
        )
    })
}

/// The `return` that follows one or more calls that log.
fn after_logs(handler: &Handler, start: usize) -> Option<usize> {
    let mut at = start;
    while handler.code(at) != word::RETURN {
        while handler.code(at + 1).is(b'.') {
            at += 2;
        }
        let is_log = handler.code(at).is_word()
            && LOGS.contains(&handler.tokens[at].text(handler.source))
            && handler.code(at + 1).is(b'(');
        is_log.then_some(())?;
        at = close_of(handler, at + 1, start + LONGEST_BODY)? + 1;
        at += usize::from(handler.code(at).is(b';'));
    }
    (at > start).then_some(at)
}

fn close_of(handler: &Handler, open: usize, limit: usize) -> Option<usize> {
    let mut depth = 0usize;
    for index in open..limit.min(handler.tokens.len()) {
        depth += usize::from(handler.code(index).opens());
        depth = depth.checked_sub(usize::from(handler.code(index).closes()))?;
        if depth == 0 {
            return Some(index);
        }
    }
    None
}

/// Where the statement ends that returns a value and ends the handler.
fn end_of_value(handler: &Handler, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    for index in start + 1..start + LONGEST_HEADER {
        let code = handler.code(index);
        let is_end = if handler.is_python {
            handler.starts_line(index)
        } else {
            code.is_any(b";}")
        };
        if depth == 0 && is_end {
            return Some(index);
        }
        depth += usize::from(code.opens());
        depth = depth.saturating_sub(usize::from(code.closes()));
    }
    None
}

fn is_empty(handler: &Handler, value: Range<usize>) -> bool {
    !value.is_empty()
        && value.into_iter().all(|index| {
            let token = &handler.tokens[index];
            let code = token.code();
            code.is_any(b"[](){},.")
                || (code == Code::STRING && token.end() - token.start() == 2)
                || is_nothing(code)
                || EMPTY_CALLS.contains(&token.text(handler.source))
        })
}

/// The first token of the function that holds the handler.
fn function_of(handler: &Handler) -> usize {
    let own = handler.tokens[handler.at].indent(handler.source);
    let first = handler.at.saturating_sub(LONGEST_FUNCTION);
    let is_outer = |&index: &usize| {
        indent_at(handler, index).is_some_and(|indent| indent < own)
            && (handler.code(index + 1) == word::DEF
                || !BLOCKS.contains(&handler.tokens[index].text(handler.source)))
    };
    (first..handler.at).rev().find(is_outer).unwrap_or(first)
}

/// The indentation of a token that starts a line and closes no bracket.
fn indent_at(handler: &Handler, index: usize) -> Option<usize> {
    let token = handler.tokens.get(index)?;
    let starts = token.starts_line() && !token.code().closes();
    starts.then(|| token.indent(handler.source))
}

/// Whether the function also returns nothing for a reason that is no error.
fn also_returns_nothing(handler: &Handler, function: usize, end: usize) -> bool {
    let outer = indent_at(handler, function).unwrap_or(0);
    let limit = handler.tokens.len().min(end + LONGEST_FUNCTION);
    let last = (end..limit)
        .find(|&index| indent_at(handler, index).is_some_and(|indent| indent <= outer))
        .unwrap_or(limit);
    (function..handler.at).chain(end..last).any(|index| {
        let returns = handler.code(index) == word::RETURN;
        let is_bare = handler.starts_line(index + 1) || handler.code(index + 1).is(b';');
        returns && (is_bare || is_nothing(handler.code(index + 1)))
    })
}

/// Whether the function is where errors have to stop, or says that it may come back with nothing.
fn may_come_back_with_nothing(handler: &Handler, function: usize) -> bool {
    let name = (function..handler.at.min(function + LONGEST_HEADER))
        .find(|&index| handler.code(index).is_word() && handler.code(index + 1).is_any(b"(=<:"));
    let Some(name) = name else {
        return false;
    };
    let name = handler.tokens[name]
        .text(handler.source)
        .to_ascii_lowercase();
    let starts = [&b"main"[..], b"on_", b"handle", b"try"]
        .iter()
        .any(|start| name.starts_with(start));
    starts
        || MAY_FAIL
            .iter()
            .any(|part| memmem::find(&name, part).is_some())
}

/// Whether the `try` only asks a parser if a text is valid.
fn only_parses(handler: &Handler) -> bool {
    let mut depth = 0usize;
    let mut statements = 0;
    let mut parses = false;
    for index in (handler.at.saturating_sub(LONGEST_QUESTION)..handler.at).rev() {
        let code = handler.code(index);
        depth += usize::from(code.closes());
        depth = depth.saturating_sub(usize::from(code.opens()));
        if depth == 0 {
            return parses && statements < 2;
        }
        let text = handler.tokens[index].text(handler.source);
        parses |= matches!(text, b"JSON" | b"URL" | b"atob" | b"decodeURIComponent");
        statements += usize::from(depth == 1 && code.is(b';'));
    }
    false
}

fn is_nothing(code: Code) -> bool {
    matches!(code, word::NONE | word::NULL | word::UNDEFINED)
}
