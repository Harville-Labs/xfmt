use xfmt_syntax::{Grammar, Syntax};

use crate::{
    Finding, Rule,
    token::{Token, TokenKind},
};

const MAX_DEPTH: usize = 4;

const PYTHON_BLOCKS: &[&[u8]] = &[b"if", b"for", b"while", b"try", b"with", b"match", b"async"];
const BRACE_BLOCKS: &[&[u8]] = &[
    b"if", b"for", b"while", b"try", b"switch", b"match", b"loop", b"do", b"select",
];
const CONTINUATIONS: &[&[u8]] = &[b"else", b"catch", b"finally"];

pub(crate) fn check(syntax: &Syntax, source: &[u8], tokens: &[Token], findings: &mut Vec<Finding>) {
    match syntax.name {
        "Python" => python(source, tokens, findings),
        "Rust" | "C" | "C++" | "TypeScript" | "Go" | "Java" | "Kotlin" | "Swift" | "C#" | "Zig" => {
            braces(syntax, source, tokens, findings);
        }
        _ => {}
    }
}

fn python(source: &[u8], tokens: &[Token], findings: &mut Vec<Finding>) {
    let mut open: Vec<(usize, bool)> = Vec::new();
    let mut brackets = 0usize;
    let mut previous_end = 0;
    for (index, token) in tokens.iter().enumerate() {
        let gap = &source[previous_end..token.start()];
        previous_end = token.end();
        let newline = memchr::memrchr(b'\n', gap);
        let continued = memchr::memchr(b'\\', gap).is_some()
            || (index > 0 && tokens[index - 1].text(source) == b"\\");
        if brackets == 0 && !continued && (index == 0 || newline.is_some()) {
            let indent = gap.len() - newline.map_or(0, |at| at + 1);
            while open.last().is_some_and(|&(column, _)| column >= indent) {
                open.pop();
            }
            let word = token.text(source);
            if matches!(word, b"def" | b"class") {
                open.clear();
            } else if PYTHON_BLOCKS.contains(&word) && opens_block(source, &tokens[index..]) {
                open.push((indent, true));
                report(open.len(), token.start(), findings);
            }
        }
        if token.kind == TokenKind::Symbol {
            match source[token.start()] {
                b'(' | b'[' | b'{' => brackets += 1,
                b')' | b']' | b'}' => brackets = brackets.saturating_sub(1),
                _ => {}
            }
        }
    }
}

fn opens_block(source: &[u8], tokens: &[Token]) -> bool {
    let first = tokens[0].text(source);
    let second = tokens.get(1).map_or(&b""[..], |token| token.text(source));
    match first {
        b"async" => matches!(second, b"for" | b"with"),
        b"match" => !matches!(second, b"=" | b"." | b"," | b")" | b":"),
        _ => true,
    }
}

fn braces(syntax: &Syntax, source: &[u8], tokens: &[Token], findings: &mut Vec<Finding>) {
    let mut open: Vec<Option<usize>> = Vec::new();
    let mut depth = 0;
    let mut pending: Option<(usize, bool)> = None;
    let mut parentheses = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        let text = token.text(source);
        if token.kind == TokenKind::Word {
            let is_member = index > 0 && tokens[index - 1].text(source) == b".";
            let is_key = tokens
                .get(index + 1)
                .is_some_and(|next| next.text(source) == b":")
                && syntax.grammar == Grammar::EcmaScript;
            let is_block = BRACE_BLOCKS.contains(&text) || CONTINUATIONS.contains(&text);
            if is_block && !is_member && !is_key && pending.is_none() {
                pending = Some((token.start(), CONTINUATIONS.contains(&text)));
            }
            continue;
        }
        match text {
            b"(" => parentheses += 1,
            b")" => parentheses = parentheses.saturating_sub(1),
            b"{" => {
                let opened = pending.take();
                open.push(opened.map(|_| depth));
                if let Some((start, is_continuation)) = opened {
                    depth += 1;
                    if !is_continuation {
                        report(depth, start, findings);
                    }
                }
            }
            b"}" => {
                if let Some(Some(outer)) = open.pop() {
                    depth = outer;
                }
                pending = None;
            }
            b";" if parentheses == 0 => pending = None,
            _ => {}
        }
    }
}

fn report(depth: usize, offset: usize, findings: &mut Vec<Finding>) {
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
