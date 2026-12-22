use xfmt_syntax::{Grammar, Syntax};

use crate::{
    Finding, Rule,
    code::{Code, word},
    token::Token,
};

const MAX_DEPTH: usize = 4;

pub(crate) fn check(syntax: &Syntax, tokens: &[Token], findings: &mut Vec<Finding>) {
    match syntax.name {
        "Rust" | "C" | "C++" | "TypeScript" | "Go" | "Java" | "Kotlin" | "Swift" | "C#" | "Zig" => {
            braces(syntax, tokens, findings);
        }
        _ => {}
    }
}

fn braces(syntax: &Syntax, tokens: &[Token], findings: &mut Vec<Finding>) {
    let mut open: Vec<Option<usize>> = Vec::new();
    let mut depth = 0;
    let mut pending: Option<(usize, bool)> = None;
    let mut parentheses = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        let code = token.code();
        if code.is_word() {
            let is_continuation = matches!(code, word::ELSE | word::CATCH | word::FINALLY);
            if !(is_continuation || starts_block(code)) || pending.is_some() {
                continue;
            }
            let is_member = index > 0 && tokens[index - 1].code().is(b'.');
            let is_key = tokens
                .get(index + 1)
                .is_some_and(|next| next.code().is(b':'))
                && matches!(syntax.grammar, Grammar::EcmaScript(_));
            if !is_member && !is_key {
                pending = Some((token.start(), is_continuation));
            }
            continue;
        }
        if code.is(b'(') {
            parentheses += 1;
        } else if code.is(b')') {
            parentheses = parentheses.saturating_sub(1);
        } else if code.is(b'{') {
            let opened = pending.take();
            open.push(opened.map(|_| depth));
            if let Some((start, is_continuation)) = opened {
                depth += 1;
                if !is_continuation {
                    report(depth, start, findings);
                }
            }
        } else if code.is(b'}') {
            if let Some(Some(outer)) = open.pop() {
                depth = outer;
            }
            pending = None;
        } else if code.is(b';') && parentheses == 0 {
            pending = None;
        }
    }
}

fn starts_block(code: Code) -> bool {
    matches!(
        code,
        word::IF
            | word::FOR
            | word::WHILE
            | word::TRY
            | word::SWITCH
            | word::MATCH
            | word::LOOP
            | word::DO
            | word::SELECT
    )
}

pub(crate) fn report(depth: usize, offset: usize, findings: &mut Vec<Finding>) {
    if depth == MAX_DEPTH + 1 {
        findings.push(Finding {
            rule: Rule::Nesting,
            offset,
            message: format!(
                "Nested {depth} levels deep, over the limit of {MAX_DEPTH}. Return early or extract a function."
            ),
        });
    }
}
