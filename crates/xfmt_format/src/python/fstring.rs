use memchr::{memchr, memchr2, memchr3};
use xfmt_layout::Doc;
use xfmt_syntax::{Grammar, LANGUAGES, Scanner};

use super::{
    head::Head,
    lex::{Lexer, Unit},
    spacing,
    strings::{self, Prefix},
    token::{Kind, TRIPLE, Token},
};

const MAX_NESTING: usize = 8;

/// The string a replacement field sits in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Context {
    pub(crate) quote: u8,
    pub(crate) wanted: u8,
    pub(crate) marks: usize,
}

/// Finds the end of the replacement field that opens at `at`, past its closing brace.
pub(crate) fn field_end(body: &[u8], at: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut next = at;
    while next < body.len() {
        match body[next] {
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(next + 1);
                }
            }
            b':' if depth == 1 => return spec_end(body, next + 1),
            quote @ (b'"' | b'\'') => {
                next = quoted_end(body, next, quote)?;
                continue;
            }
            _ => {}
        }
        next += 1;
    }
    None
}

fn spec_end(body: &[u8], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, byte) in body[from..].iter().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' if depth == 0 => return Some(from + offset + 1),
            b'}' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn quoted_end(body: &[u8], at: usize, quote: u8) -> Option<usize> {
    let marks = if body[at..].starts_with(&[quote; 3]) {
        3
    } else {
        1
    };
    let mut next = at + marks;
    loop {
        next += memchr2(quote, b'\\', body.get(next..)?)?;
        if body[next] == b'\\' {
            next += 2;
        } else if marks == 1 || body[next..].starts_with(&[quote; 3]) {
            return Some(next + marks);
        } else {
            next += 1;
        }
    }
}

/// Writes a replacement field, braces included, with tidy spacing. Returns false when the
/// field cannot be written inside the wanted quotes.
pub(crate) fn write_field(field: &[u8], context: Context, out: &mut Vec<u8>) -> bool {
    write_nested(field, context, 0, out)
}

fn write_nested(field: &[u8], context: Context, depth: usize, out: &mut Vec<u8>) -> bool {
    let inner = &field[1..field.len() - 1];
    if is_simple(inner) {
        out.extend_from_slice(field);
        return true;
    }
    let keeps_quotes = context.quote == context.wanted;
    let split = split(inner);
    let expression = &inner[..split.expression];
    let rest = &inner[split.expression..];
    if split.debug || depth > MAX_NESTING {
        out.extend_from_slice(field);
        return keeps_quotes || memchr3(b'"', b'\'', b'\\', field).is_none();
    }
    out.push(b'{');
    let start = out.len();
    if !write_expression(expression, context, out) {
        return false;
    }
    let leftmost = out[start..].iter().find(|&&byte| byte != b'(');
    if leftmost == Some(&b'{') {
        out.insert(start, b' ');
        if out.last() == Some(&b'}') {
            out.push(b' ');
        }
    }
    let (conversion, spec) = match memchr(b':', rest) {
        Some(colon) => rest.split_at(colon),
        None => (rest, &rest[rest.len()..]),
    };
    out.extend_from_slice(conversion.trim_ascii());
    let written = write_spec(spec, context, depth, out);
    out.push(b'}');
    written
}

fn write_spec(spec: &[u8], context: Context, depth: usize, out: &mut Vec<u8>) -> bool {
    let mut at = 0;
    while let Some(brace) = memchr(b'{', &spec[at..]).map(|offset| at + offset) {
        let Some(end) = field_end(spec, brace) else {
            return false;
        };
        if !write_literal(&spec[at..brace], context, out)
            || !write_nested(&spec[brace..end], context, depth + 1, out)
        {
            return false;
        }
        at = end;
    }
    write_literal(&spec[at..], context, out)
}

fn write_literal(text: &[u8], context: Context, out: &mut Vec<u8>) -> bool {
    out.extend_from_slice(text);
    context.quote == context.wanted || memchr3(b'"', b'\'', b'\\', text).is_none()
}

fn is_simple(inner: &[u8]) -> bool {
    inner
        .iter()
        .all(|&byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.'))
}

struct Split {
    expression: usize,
    debug: bool,
}

fn split(inner: &[u8]) -> Split {
    let mut depth = 0usize;
    let mut at = 0;
    while at < inner.len() {
        let byte = inner[at];
        let next = inner.get(at + 1).copied();
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'"' | b'\'' => {
                at = quoted_end(inner, at, byte).unwrap_or(inner.len());
                continue;
            }
            b'!' | b'=' | b'<' | b'>' if next == Some(b'=') => at += 1,
            b'=' if depth == 0 => {
                return Split {
                    expression: at,
                    debug: true,
                };
            }
            b'!' | b':' if depth == 0 => {
                return Split {
                    expression: at,
                    debug: false,
                };
            }
            _ => {}
        }
        at += 1;
    }
    Split {
        expression: inner.len(),
        debug: false,
    }
}

fn write_expression(expression: &[u8], context: Context, out: &mut Vec<u8>) -> bool {
    let Some(syntax) = LANGUAGES
        .iter()
        .find(|syntax| syntax.grammar == Grammar::Python)
    else {
        return false;
    };
    let mut spans = Vec::new();
    Scanner::new(syntax).scan(expression, |span| spans.push(span));
    let mut lexer = Lexer::nested(expression, &spans);
    let mut unit = Unit::new();
    let mut doc = Doc::default();
    let lexed = matches!(lexer.next(&mut unit, &mut doc), Ok(true));
    if !lexed || !unit.comments.is_empty() || !unit.leading.is_empty() {
        return false;
    }
    if unit
        .tokens
        .last()
        .is_none_or(|last| last.kind == Kind::Comma)
    {
        return false;
    }
    unit.head = Head::Expression;
    if spacing::annotate(&mut unit).is_err() {
        return false;
    }
    for token in &unit.tokens {
        if token.space {
            out.push(b' ');
        }
        if token.kind != Kind::String {
            out.extend_from_slice(doc.bytes(expression, token.text()));
        } else if !write_string(expression, token, context, out) {
            return false;
        }
    }
    true
}

fn write_string(source: &[u8], token: &Token, context: Context, out: &mut Vec<u8>) -> bool {
    let text = token.source(source);
    let Some(prefix_length) = memchr2(b'"', b'\'', text) else {
        return false;
    };
    let (prefix, quoted) = text.split_at(prefix_length);
    let quote = quoted[0];
    let body = &quoted[1..quoted.len() - 1];
    let plain = token.flags & TRIPLE == 0 && memchr3(b'"', b'\'', b'\\', body).is_none();
    if !plain {
        out.extend_from_slice(text);
        return context.quote == context.wanted;
    }
    let wanted = match (context.marks, context.wanted) {
        (1, b'"') => b'\'',
        _ => b'"',
    };
    strings::write_prefix(prefix, out);
    out.push(wanted);
    let written = strings::write_body(body, quote, wanted, 1, Prefix::of(prefix), out);
    out.push(wanted);
    written
}
