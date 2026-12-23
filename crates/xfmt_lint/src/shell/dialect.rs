use xfmt_format::shell::{Dialect, Kind, Script, Token, dialect};

use super::{Code, Form};
use crate::{Finding, Rule};

const MESSAGE: &str = "This needs Bash, but the first line runs the script with `sh`. Write `#!/usr/bin/env bash`, or use what `sh` has.";
const VERSIONS: &[&[u8]] = &[b"BASH_VERSION", b"ZSH_VERSION", b"KSH_VERSION"];

/// Reports the first thing in a script for `sh` that only Bash has.
pub(super) fn check(code: &Code, script: &Script, findings: &mut Vec<Finding>) {
    let asks = |name: &&[u8]| memchr::memmem::find(code.source, name).is_some();
    if dialect(code.source) != Some(Dialect::Posix) || VERSIONS.iter().any(asks) {
        return;
    }
    let tokens = script.tokens.iter().chain(&script.quoted);
    let token = tokens
        .filter(|token| is_bash(code.source, token))
        .map(Token::start)
        .min();
    let command = code.commands.iter().find_map(|command| {
        let compares = code.name(command) == b"[" && command.form == Form::Simple;
        let words = &code.words[command.words.clone()];
        words
            .iter()
            .find(|word| compares && code.text(word) == b"==")
            .map(|word| word.start)
    });
    let first = match (token, command) {
        (Some(token), Some(command)) => Some(token.min(command)),
        (token, command) => token.or(command),
    };
    if let Some(first) = first {
        findings.push(Finding::new(Rule::BashInSh, first, MESSAGE));
    }
}

fn is_bash(source: &[u8], token: &Token) -> bool {
    let text = token.text(source);
    match token.kind {
        Kind::TestOpen | Kind::ArrayOpen | Kind::Function => true,
        Kind::Redirect => text == b"<<<" || text.starts_with(b"&>"),
        Kind::SubstitutionOpen => matches!(text, b"<(" | b">("),
        Kind::Word => token.starts_command() && matches!(text, b"source" | b"let" | b"declare"),
        _ => false,
    }
}
