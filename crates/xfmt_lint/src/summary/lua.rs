//! Finds the functions of Luau and Lua files, and the names in them.

use crate::{
    code::{Code, word},
    token::{Token, close_within},
};

use super::{code_at, outline::Body};

const LONGEST_HEADER: usize = 256;
const LONGEST_LIST: usize = 48;

/// What an `end`, `else` or `until` belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Statement,
    /// An `if` that gives a value has an `else` and no `end`.
    Value,
    Repeat,
    Function(Option<usize>),
}

pub(super) fn read(source: &[u8], tokens: &[Token], most: usize, bodies: &mut Vec<Body>) {
    let mut open = Vec::new();
    let mut after_value = false;
    let mut functions = 0;
    for (index, token) in tokens.iter().enumerate() {
        if !token.code().is_word() {
            continue;
        }
        match token.text(source) {
            b"if" => {
                let is_value = gives_value(source, tokens, index, after_value);
                open.push(if is_value {
                    Open::Value
                } else {
                    Open::Statement
                });
            }
            b"then" => after_value = open.last() == Some(&Open::Value),
            b"else" => {
                after_value = open.last() == Some(&Open::Value);
                if after_value {
                    open.pop();
                }
            }
            b"do" => open.push(Open::Statement),
            b"repeat" => open.push(Open::Repeat),
            b"until" if open.pop() != Some(Open::Repeat) => return,
            b"function" => {
                let body = (functions < most).then(|| header(source, tokens, index));
                let body = body.flatten().map(|body| {
                    bodies.push(body);
                    bodies.len() - 1
                });
                functions += 1;
                open.push(Open::Function(body));
            }
            b"end" => match open.pop() {
                Some(Open::Statement) => {}
                Some(Open::Function(body)) => {
                    functions -= 1;
                    if let Some(body) = body {
                        bodies[body].end = index;
                    }
                }
                _ => return,
            },
            _ => {}
        }
    }
}

/// Whether an `if` stands where a value has to.
fn gives_value(source: &[u8], tokens: &[Token], index: usize, after_value: bool) -> bool {
    let Some(before) = index.checked_sub(1) else {
        return false;
    };
    let code = code_at(tokens, before);
    let text = tokens[before].text(source);
    if code.is_word() {
        return match text {
            b"then" | b"else" => after_value,
            b"return" | b"and" | b"or" | b"not" | b"in" | b"if" | b"elseif" | b"while"
            | b"until" => true,
            _ => false,
        };
    }
    if code.is(b'.') {
        let dots = tokens[..index].iter().rev();
        return dots.take(3).take_while(|dot| dot.code().is(b'.')).count() < 3;
    }
    let starts_value = code.is_string() && text.ends_with(b"{");
    starts_value
        || !(code.is_string()
            || code == Code::NUMBER
            || code.is_any(b")]};>?")
            || code == Code::ARROW)
}

fn header(source: &[u8], tokens: &[Token], keyword: usize) -> Option<Body> {
    let mut name = keyword;
    let mut open = keyword + 1;
    while code_at(tokens, open).is_word() || code_at(tokens, open).is_any(b".:") {
        name = open;
        open += 1;
    }
    let mut depth = 0usize;
    while code_at(tokens, open).is(b'<') || depth > 0 {
        let code = code_at(tokens, open);
        depth += usize::from(code.is(b'<'));
        depth -= usize::from(code.is(b'>'));
        open += 1;
        if code == Code::NONE || open > name + LONGEST_HEADER {
            return None;
        }
    }
    if !code_at(tokens, open).is(b'(') {
        return None;
    }
    let is_value = name == keyword && keyword > 1 && code_at(tokens, keyword - 1).is(b'=');
    if is_value && code_at(tokens, keyword - 2).is_word() {
        name = keyword - 2;
    }
    let close = close_within(tokens, open, LONGEST_HEADER)?;
    Some(Body {
        name,
        is_named: name != keyword && tokens[name].text(source) != b"end",
        parameters: open + 1..close,
        start: close + 1,
        end: 0,
    })
}

/// Calls `bind` for each name that the statement or the function at a token declares.
pub(super) fn bind(source: &[u8], tokens: &[Token], index: usize, bind: &mut impl FnMut(Code)) {
    let code = tokens[index].code();
    let end = match tokens[index].text(source) {
        b"for" | b"local" => index + LONGEST_LIST,
        b"function" => {
            let end = index + LONGEST_LIST;
            let open = (index..end).find(|&at| code_at(tokens, at).is(b'('));
            let close = open.and_then(|open| close_within(tokens, open, LONGEST_HEADER));
            let (Some(open), Some(close)) = (open, close) else {
                return;
            };
            for at in open + 1..close {
                if code_at(tokens, at).is_word() && code_at(tokens, at - 1).is_any(b"(,") {
                    bind(code_at(tokens, at));
                }
            }
            return;
        }
        _ => return,
    };
    let mut depth = 0usize;
    for at in index + 1..end {
        let here = code_at(tokens, at);
        if here.opens() {
            depth += 1;
        } else if here.closes() {
            depth = depth.saturating_sub(1);
        }
        let starts_next =
            code != word::FOR && depth == 0 && tokens.get(at).is_none_or(Token::starts_line);
        if here.is(b'=') || here == word::IN || starts_next {
            return;
        }
        if depth == 0 && here.is_word() && (at == index + 1 || code_at(tokens, at - 1).is(b',')) {
            bind(here);
        }
    }
}
