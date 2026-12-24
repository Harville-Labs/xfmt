use std::path::Path;

use crate::{code::word, token::Token};

use super::{Script, Spots, Summary, code_at, links::Kind, names::Names, results};

/// How many brackets there are around a type in `type (...)`.
const GROUP_DEPTH: usize = 1;

/// Notes what a Go file declares that can be called, and the functions and types that it doesn't use
/// itself, unless other programs can use them.
pub(super) fn read(script: Script, tokens: &[Token], names: &Names, summary: &mut Summary) {
    let links = &mut summary.links;
    let callables = &mut summary.results.callables;
    let is_for_others = !is_internal(script.path) && !is_program(&script, tokens);
    let mut spots = Spots::new(script.source, script.start);
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        let code = token.code();
        if !code.is_word() {
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth = depth.saturating_sub(1);
            }
            continue;
        }
        let kind = match code {
            word::FUNC => Kind::Function,
            word::TYPE => Kind::Type,
            word::INTERFACE | word::STRUCT if depth <= GROUP_DEPTH => {
                results::members(script.source, tokens, index, callables);
                continue;
            }
            _ => continue,
        };
        if kind == Kind::Function && depth == 0 && token.starts_line() {
            callables.extend(results::function(script.source, tokens, index));
        }
        let name = index + 1;
        if depth > 0 || !token.starts_line() || !code_at(tokens, name).is_word() {
            continue;
        }
        let text = tokens[name].text(script.source);
        let is_exported = text.first().is_some_and(u8::is_ascii_uppercase);
        let is_run_by_go = matches!(text, b"main" | b"init")
            || [&b"Test"[..], b"Benchmark", b"Fuzz", b"Example"]
                .iter()
                .any(|start| text.starts_with(start));
        let end = end_of(tokens, name);
        if (is_exported && is_for_others)
            || is_run_by_go
            || code_at(tokens, name).is_listed()
            || follows_directive(&script, token.start())
            || !names.are_all_within(code_at(tokens, name), name, end)
        {
            continue;
        }
        let spot = spots.locate(tokens[name].start());
        links.leave_unused(spot, text, kind, is_exported);
    }
}

/// Hands over each import of a Go file, with where its text starts.
pub(crate) fn each_import(source: &[u8], tokens: &[Token], mut found: impl FnMut(usize, &str)) {
    let mut is_import = false;
    for token in tokens {
        let code = token.code();
        if token.starts_line() && code == word::IMPORT {
            is_import = true;
        } else if matches!(code, word::FUNC | word::TYPE | word::VAR | word::CONST) {
            return;
        } else if is_import && code.is_string() {
            let text = String::from_utf8_lossy(token.text(source));
            found(token.start(), text.trim_matches(['"', '`']));
        }
    }
}

fn is_internal(path: &Path) -> bool {
    path.iter().any(|part| part == "internal")
}

fn is_program(script: &Script, tokens: &[Token]) -> bool {
    let package = tokens
        .windows(2)
        .take(16)
        .find(|pair| pair[0].starts_line() && pair[0].text(script.source) == b"package");
    package.is_some_and(|pair| pair[1].text(script.source) == b"main")
}

/// The first token after a declaration, which is the next one at the top level that starts a line.
fn end_of(tokens: &[Token], name: usize) -> usize {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(name) {
        let code = token.code();
        if depth == 0 && token.starts_line() {
            return index;
        }
        if code.opens() {
            depth += 1;
        } else if code.closes() {
            depth = depth.saturating_sub(1);
        }
    }
    tokens.len()
}

/// Whether the line above is a comment such as `//export name` that hands the name to a tool.
fn follows_directive(script: &Script, start: usize) -> bool {
    let above = script.source[..start].trim_ascii_end();
    let line = memchr::memrchr(b'\n', above).map_or(0, |newline| newline + 1);
    let line = &above[line..];
    line.starts_with(b"//export ") || line.starts_with(b"//go:")
}
