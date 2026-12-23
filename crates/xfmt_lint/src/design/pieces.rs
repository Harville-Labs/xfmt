//! The tokens of code, and how brackets and commas divide them.

use std::ops::Range;

use xfmt_syntax::{Dialect, Scanner, Span, Syntax, script};

use crate::{code::Code, token::Tokens};

/// A token, by its place in the whole file.
#[derive(Debug, Clone, Copy)]
pub(super) struct Piece {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) code: Code,
    pub(super) starts_line: bool,
}

/// Splits code into tokens, reusing its buffers.
pub(super) struct Lexer {
    scanner: Scanner,
    tokens: Tokens,
    spans: Vec<Span>,
}

impl Default for Lexer {
    fn default() -> Self {
        Self {
            scanner: Scanner::new(script(Dialect::TypeScript)),
            tokens: Tokens::default(),
            spans: Vec::new(),
        }
    }
}

impl Lexer {
    pub(super) fn expression(&mut self, source: &[u8], range: Range<usize>) -> Vec<Piece> {
        let syntax = script(Dialect::TypeScript);
        self.spans.clear();
        let spans = &mut self.spans;
        let code = &source[range.clone()];
        self.scanner.scan(code, |span| spans.push(span));
        pieces(&mut self.tokens, syntax, code, &self.spans, range.start)
    }

    pub(super) fn file(
        &mut self,
        syntax: &'static Syntax,
        source: &[u8],
        range: Range<usize>,
    ) -> Vec<Piece> {
        self.spans.clear();
        let spans = &mut self.spans;
        let code = &source[range.clone()];
        Scanner::new(syntax).scan(code, |span| spans.push(span));
        pieces(&mut self.tokens, syntax, code, &self.spans, range.start)
    }
}

fn pieces(
    tokens: &mut Tokens,
    syntax: &'static Syntax,
    code: &[u8],
    spans: &[Span],
    base: usize,
) -> Vec<Piece> {
    tokens.read(syntax, code, spans);
    let pieces = tokens.list.iter().map(|token| Piece {
        start: base + token.start(),
        end: base + token.end(),
        code: token.code(),
        starts_line: token.starts_line(),
    });
    pieces.collect()
}

/// Finds the end of the code that starts after a brace.
pub(super) fn hole_end(source: &[u8], from: usize, limit: usize) -> usize {
    let mut depth = 0usize;
    let mut quote = None;
    let mut at = from;
    while at < limit {
        let byte = source[at];
        match quote {
            _ if byte == b'\\' => at += 1,
            Some(b'`') if source[at..limit].starts_with(b"${") => {
                at = hole_end(source, at + 2, limit);
            }
            Some(open) if byte == open => quote = None,
            Some(_) => {}
            None => match byte {
                b'"' | b'\'' | b'`' => quote = Some(byte),
                b'{' => depth += 1,
                b'}' if depth == 0 => return at,
                b'}' => depth -= 1,
                _ => {}
            },
        }
        at += 1;
    }
    limit
}

/// Finds the first token outside any brackets that `is_wanted`.
pub(super) fn top_level(code: &[Piece], is_wanted: impl Fn(usize) -> bool) -> Option<usize> {
    let mut depth = 0usize;
    (0..code.len()).find(|&at| {
        let token = code[at].code;
        if token.closes() && depth > 0 {
            depth -= 1;
            return false;
        }
        let is_found = depth == 0 && is_wanted(at);
        depth += usize::from(token.opens());
        is_found
    })
}

pub(super) fn close_of(code: &[Piece], open: usize) -> Option<usize> {
    if !code.get(open)?.code.opens() {
        return None;
    }
    let mut depth = 0usize;
    for (at, piece) in code.iter().enumerate().skip(open) {
        if piece.code.opens() {
            depth += 1;
        } else if piece.code.closes() {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(at);
            }
        }
    }
    None
}

/// Splits code at a symbol outside any brackets, and leaves out what is empty.
pub(super) fn split_at(code: &[Piece], symbol: u8) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut from = 0;
    while from < code.len() {
        let end = top_level(&code[from..], |at| code[from + at].code.is(symbol));
        let end = end.map_or(code.len(), |end| from + end);
        if end > from {
            ranges.push(from..end);
        }
        from = end + 1;
    }
    ranges
}

/// Splits `key: value`.
pub(super) fn split_entry(entry: &[Piece]) -> Option<(Piece, &[Piece])> {
    let colon = entry.get(1).filter(|colon| colon.code.is(b':'))?;
    debug_assert!(colon.start >= entry[0].end);
    Some((entry[0], &entry[2..]))
}

pub(super) fn without_parentheses(code: &[Piece]) -> (usize, &[Piece]) {
    let mut from = 0;
    let mut inner = code;
    while inner.len() > 1 && inner[0].code.is(b'(') && close_of(inner, 0) == Some(inner.len() - 1) {
        inner = &inner[1..inner.len() - 1];
        from += 1;
    }
    (from, inner)
}

/// Finds the `?` and the `:` of a choice.
pub(super) fn ternary(code: &[Piece]) -> Option<(usize, usize)> {
    let is_mark = |at: usize| code.get(at).is_some_and(|piece| piece.code.is(b'?'));
    let is_choice = |at: usize| {
        let is_chain = code.get(at + 1).is_some_and(|next| next.code.is(b'.'));
        is_mark(at) && !is_mark(at + 1) && !(at > 0 && is_mark(at - 1)) && !is_chain
    };
    let question = top_level(code, is_choice)?;
    let rest = &code[question + 1..];
    let mut open = 0usize;
    let mut depth = 0usize;
    for (at, piece) in rest.iter().enumerate() {
        if piece.code.opens() {
            depth += 1;
        } else if piece.code.closes() {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && is_choice(question + 1 + at) {
            open += 1;
        } else if depth == 0 && piece.code.is(b':') {
            if open == 0 {
                return Some((question, question + 1 + at));
            }
            open -= 1;
        }
    }
    None
}
