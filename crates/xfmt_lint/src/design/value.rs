//! Finds the class names in the code that puts them together.

use std::{collections::HashMap, ops::Range};

use xfmt_syntax::{Dialect, Scanner, Span, Syntax, script};

use crate::{
    code::{Code, word},
    token::Tokens,
};

/// Functions that join class names.
const JOINERS: &[&[u8]] = &[
    b"cn",
    b"cx",
    b"clsx",
    b"twMerge",
    b"twJoin",
    b"classNames",
    b"classnames",
];
/// Functions that take class names for each variant of a component.
const VARIANTS: &[&[u8]] = &[b"cva", b"tv"];
const DEEPEST: usize = 24;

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
    fn expression(&mut self, source: &[u8], range: Range<usize>) -> Vec<Piece> {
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

/// Whether the names in an object are its keys, as in `{ "font-bold": isOpen }`, or its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Keys,
    Values,
}

/// Whether a value touches what is before and after it, with no space between them.
#[derive(Debug, Clone, Copy, Default)]
struct Touching {
    before: bool,
    after: bool,
}

/// What an expression has at one of its ends, next to another part of the same text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Edge {
    Space,
    Unknown,
    Letters,
}

enum Part {
    Text(Range<usize>),
    Code(Vec<Piece>),
}

/// A class name as it is in the source, or the start of one that code finishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Name {
    pub(super) range: Range<usize>,
    pub(super) is_cut: bool,
}

/// Reads the values of one file.
pub(super) struct Reader<'a> {
    pub(super) source: &'a [u8],
    pub(super) lexer: &'a mut Lexer,
    /// The values of constants, by name.
    pub(super) constants: HashMap<&'a [u8], Vec<Piece>>,
    pub(super) names: Vec<Name>,
    depth: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(source: &'a [u8], lexer: &'a mut Lexer) -> Self {
        Self {
            source,
            lexer,
            constants: HashMap::new(),
            names: Vec::new(),
            depth: 0,
        }
    }

    pub(super) fn text(&self, piece: &Piece) -> &'a [u8] {
        &self.source[piece.start..piece.end]
    }

    /// Reads the text of an attribute with `{code}` in it.
    pub(super) fn markup(&mut self, range: Range<usize>, mode: Mode) {
        let parts = self.split(range, b"{");
        if let [Part::Code(code)] = parts.as_slice() {
            self.value(code, mode, Touching::default());
        } else {
            self.parts(&parts, mode, Touching::default());
        }
    }

    pub(super) fn plain(&mut self, range: Range<usize>) {
        self.words(range, Edge::Space, Edge::Space);
    }

    pub(super) fn expression(&mut self, range: Range<usize>, mode: Mode) {
        let code = self.lexer.expression(self.source, range);
        self.value(&code, mode, Touching::default());
    }

    pub(super) fn code(&mut self, code: &[Piece], mode: Mode) {
        self.value(code, mode, Touching::default());
    }

    /// Splits a text at the code in it, which starts with `open` and ends with `}`.
    fn split(&mut self, range: Range<usize>, open: &[u8]) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut from = range.start;
        let mut at = range.start;
        while at < range.end {
            if self.source[at] == b'\\' {
                at += 2;
            } else if self.source[at..range.end].starts_with(open) {
                let inner = at + open.len();
                let end = hole_end(self.source, inner, range.end);
                if at > from {
                    parts.push(Part::Text(from..at));
                }
                parts.push(Part::Code(self.lexer.expression(self.source, inner..end)));
                at = (end + 1).min(range.end);
                from = at;
            } else {
                at += 1;
            }
        }
        if range.end > from {
            parts.push(Part::Text(from..range.end));
        }
        parts
    }

    fn value(&mut self, code: &[Piece], mode: Mode, touching: Touching) {
        if self.depth == DEEPEST {
            return;
        }
        self.depth += 1;
        match self.shape(code) {
            Shape::Choice(choices) => {
                for choice in choices {
                    self.value(&code[choice], mode, touching);
                }
            }
            Shape::Sum(terms) => {
                let parts: Vec<_> = terms
                    .into_iter()
                    .map(|term| self.term(&code[term]))
                    .collect();
                self.parts(&parts, mode, touching);
            }
            Shape::Text(range) => self.parts(&[Part::Text(range)], mode, touching),
            Shape::Template(range) => {
                let parts = self.split(range, b"${");
                self.parts(&parts, mode, touching);
            }
            Shape::List(items) => {
                for item in items {
                    self.value(&code[item], mode, Touching::default());
                }
            }
            Shape::Object(entries) => {
                for entry in entries {
                    self.entry(&code[entry], mode);
                }
            }
            Shape::Variants(arguments) => {
                for argument in arguments {
                    self.variants(&code[argument]);
                }
            }
            Shape::Constant(name) => {
                if let Some(value) = self.constants.get(name).cloned() {
                    self.value(&value, mode, touching);
                }
            }
            Shape::Other => {}
        }
        self.depth -= 1;
    }

    fn term(&self, code: &[Piece]) -> Part {
        match self.shape(code) {
            Shape::Text(range) => Part::Text(range),
            _ => Part::Code(code.to_vec()),
        }
    }

    fn parts(&mut self, parts: &[Part], mode: Mode, touching: Touching) {
        let is_space = |at: usize| self.source[at].is_ascii_whitespace();
        let edges: Vec<(Edge, Edge)> = parts
            .iter()
            .map(|part| match part {
                Part::Text(range) if range.is_empty() => (Edge::Space, Edge::Space),
                Part::Text(range) => {
                    let edge = |at| if is_space(at) { Edge::Space } else { Edge::Letters };
                    (edge(range.start), edge(range.end - 1))
                }
                Part::Code(code) => (self.edge(code, true), self.edge(code, false)),
            })
            .collect();
        for (at, part) in parts.iter().enumerate() {
            let before = match at.checked_sub(1) {
                Some(before) => edges[before].1,
                None if touching.before => Edge::Letters,
                None => Edge::Space,
            };
            let after = match edges.get(at + 1) {
                Some(edge) => edge.0,
                None if touching.after => Edge::Letters,
                None => Edge::Space,
            };
            match part {
                Part::Text(range) => self.words(range.clone(), before, after),
                Part::Code(code) => {
                    let touching = Touching {
                        before: before != Edge::Space,
                        after: after != Edge::Space,
                    };
                    self.value(code, mode, touching);
                }
            }
        }
    }

    /// Notes each word of a text, apart from those that go on in what is around it.
    fn words(&mut self, range: Range<usize>, before: Edge, after: Edge) {
        let mut at = range.start;
        while at < range.end {
            let rest = &self.source[at..range.end];
            let space = rest.iter().take_while(|byte| byte.is_ascii_whitespace());
            let start = at + space.count();
            let rest = &self.source[start..range.end];
            let length = rest.iter().take_while(|byte| !byte.is_ascii_whitespace());
            let end = start + length.count();
            at = end;
            if start == end || (start == range.start && before != Edge::Space) {
                continue;
            }
            let last = self.source[end - 1];
            let is_cut = end == range.end && after != Edge::Space;
            let is_unfinished = matches!(last, b'-' | b':' | b'[' | b'(' | b'/');
            if !is_cut || is_unfinished {
                self.names.push(Name {
                    range: start..end,
                    is_cut,
                });
            }
        }
    }

    /// What an expression has at its start or its end.
    fn edge(&self, code: &[Piece], is_start: bool) -> Edge {
        let at_end = |range: Range<usize>| {
            let text = &self.source[range];
            let byte = if is_start { text.first() } else { text.last() };
            match byte {
                Some(byte) if !byte.is_ascii_whitespace() => Edge::Letters,
                _ => Edge::Space,
            }
        };
        match self.shape(code) {
            Shape::Text(range) => at_end(range),
            Shape::Choice(choices) => {
                let edges = choices.into_iter();
                let edges = edges.map(|choice| self.edge(&code[choice], is_start));
                edges.max().unwrap_or(Edge::Unknown)
            }
            _ => Edge::Unknown,
        }
    }

    fn entry(&mut self, entry: &[Piece], mode: Mode) {
        let Some((key, value)) = split_entry(entry) else {
            if let ([name], Mode::Keys) = (entry, mode)
                && name.code.is_word()
            {
                self.names.push(Name {
                    range: name.start..name.end,
                    is_cut: false,
                });
            }
            return;
        };
        if mode == Mode::Values {
            self.value(value, mode, Touching::default());
        } else if key.code.is_string() {
            self.value(&[key], mode, Touching::default());
        } else if key.code.is_word() {
            self.names.push(Name {
                range: key.start..key.end,
                is_cut: false,
            });
        }
    }

    /// Reads what `cva(...)` and `tv(...)` take.
    fn variants(&mut self, argument: &[Piece]) {
        let Shape::Object(entries) = self.shape(argument) else {
            self.value(argument, Mode::Values, Touching::default());
            return;
        };
        for entry in entries {
            let Some((key, value)) = split_entry(&argument[entry]) else {
                continue;
            };
            match self.text(&key) {
                b"base" | b"slots" | b"variants" | b"class" | b"className" => {
                    self.value(value, Mode::Values, Touching::default());
                }
                b"compoundVariants" | b"compoundSlots" => {
                    let Shape::List(items) = self.shape(value) else {
                        continue;
                    };
                    for item in items {
                        self.compound(&value[item]);
                    }
                }
                _ => {}
            }
        }
    }

    fn compound(&mut self, item: &[Piece]) {
        let Shape::Object(entries) = self.shape(item) else {
            return;
        };
        for entry in entries {
            if let Some((key, value)) = split_entry(&item[entry])
                && matches!(self.text(&key), b"class" | b"className")
            {
                self.value(value, Mode::Values, Touching::default());
            }
        }
    }

    fn shape(&self, code: &[Piece]) -> Shape<'a> {
        let (from, code) = without_parentheses(code);
        let moved = |range: Range<usize>| range.start + from..range.end + from;
        let all = |ranges: Vec<Range<usize>>| ranges.into_iter().map(moved).collect();
        if let Some(cast) = top_level(code, |at| {
            at > 0 && matches!(self.text(&code[at]), b"as" | b"satisfies")
        }) {
            return self.shape(&code[..cast]).moved(from);
        }
        if let Some(arrow) = top_level(code, |at| code[at].code == Code::ARROW) {
            let body = arrow + 1..code.len();
            return if code.get(arrow + 1).is_some_and(|next| next.code.is(b'{')) {
                Shape::Other
            } else {
                Shape::Choice(all(vec![body]))
            };
        }
        if let Some((question, colon)) = ternary(code) {
            return Shape::Choice(all(vec![question + 1..colon, colon + 1..code.len()]));
        }
        let is_twice = |at: usize, byte| {
            code[at].code.is(byte) && code.get(at + 1).is_some_and(|next| next.code.is(byte))
        };
        if let Some(or) = top_level(code, |at| is_twice(at, b'|') || is_twice(at, b'?')) {
            return Shape::Choice(all(vec![0..or, or + 2..code.len()]));
        }
        if let Some(and) = top_level(code, |at| is_twice(at, b'&')) {
            return Shape::Choice(all(vec![and + 2..code.len()]));
        }
        let terms = split_at(code, b'+');
        if terms.len() > 1 {
            return Shape::Sum(all(terms));
        }
        self.single(code, from)
    }

    /// The shape of an expression without operators, which starts at `from` in a larger one.
    fn single(&self, code: &[Piece], from: usize) -> Shape<'a> {
        let (Some(first), Some(last)) = (code.first(), code.last()) else {
            return Shape::Other;
        };
        let inside = |open: usize, close: usize| {
            let items = split_at(&code[open + 1..close], b',').into_iter();
            let start = from + open + 1;
            items
                .map(|item| item.start + start..item.end + start)
                .collect()
        };
        if code.len() == 1 && first.code.is_string() {
            let inner = first.start + 1..first.end.saturating_sub(1).max(first.start + 1);
            return if self.source[first.start] == b'`' {
                Shape::Template(inner)
            } else {
                Shape::Text(inner)
            };
        }
        if code.len() == 1 && first.code.is_word() {
            return Shape::Constant(self.text(first));
        }
        let Some(close) = close_of(code, 0) else {
            return self.call(code, last, inside);
        };
        if first.code.is(b'[') && code.get(close + 1).is_none_or(|next| next.code.is(b'.')) {
            Shape::List(inside(0, close))
        } else if first.code.is(b'{') && close + 1 == code.len() {
            Shape::Object(inside(0, close))
        } else {
            Shape::Other
        }
    }

    fn call(
        &self,
        code: &[Piece],
        last: &Piece,
        inside: impl Fn(usize, usize) -> Vec<Range<usize>>,
    ) -> Shape<'a> {
        let is_call = code.len() > 2 && code[1].code.is(b'(') && last.code.is(b')');
        if !is_call || close_of(code, 1) != Some(code.len() - 1) {
            return Shape::Other;
        }
        let name = self.text(&code[0]);
        if JOINERS.contains(&name) || name == b"$derived" {
            Shape::List(inside(1, code.len() - 1))
        } else if VARIANTS.contains(&name) {
            Shape::Variants(inside(1, code.len() - 1))
        } else {
            Shape::Other
        }
    }

    /// Reads the calls in a script that join class names.
    pub(super) fn calls(&mut self, code: &[Piece]) {
        for at in 0..code.len() {
            let name = self.text(&code[at]);
            let is_known = JOINERS.contains(&name) || VARIANTS.contains(&name);
            let is_member = at > 0
                && (code[at - 1].code.is(b'.') || code[at - 1].code == word::FUNCTION);
            if !is_known || is_member || !code.get(at + 1).is_some_and(|next| next.code.is(b'(')) {
                continue;
            }
            if let Some(close) = close_of(code, at + 1) {
                self.value(&code[at..=close], Mode::Keys, Touching::default());
            }
        }
    }
}

/// What an expression is made of. The ranges are places in its tokens, or in the file for text.
enum Shape<'a> {
    Choice(Vec<Range<usize>>),
    Sum(Vec<Range<usize>>),
    Text(Range<usize>),
    Template(Range<usize>),
    List(Vec<Range<usize>>),
    Object(Vec<Range<usize>>),
    Variants(Vec<Range<usize>>),
    Constant(&'a [u8]),
    Other,
}

impl Shape<'_> {
    fn moved(self, by: usize) -> Self {
        let all = |ranges: Vec<Range<usize>>| {
            let ranges = ranges.into_iter();
            ranges.map(|range| range.start + by..range.end + by).collect()
        };
        match self {
            Self::Choice(ranges) => Self::Choice(all(ranges)),
            Self::Sum(ranges) => Self::Sum(all(ranges)),
            Self::List(ranges) => Self::List(all(ranges)),
            Self::Object(ranges) => Self::Object(all(ranges)),
            Self::Variants(ranges) => Self::Variants(all(ranges)),
            other => other,
        }
    }
}

/// Finds the end of the code that starts after a brace.
fn hole_end(source: &[u8], from: usize, limit: usize) -> usize {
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
        if token.closes() {
            depth = depth.saturating_sub(1);
        }
        let is_found = depth == 0 && is_wanted(at);
        if token.opens() {
            depth += 1;
        }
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
fn split_at(code: &[Piece], symbol: u8) -> Vec<Range<usize>> {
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
fn split_entry(entry: &[Piece]) -> Option<(Piece, &[Piece])> {
    let colon = entry.get(1).filter(|colon| colon.code.is(b':'))?;
    debug_assert!(colon.start >= entry[0].end);
    Some((entry[0], &entry[2..]))
}

fn without_parentheses(code: &[Piece]) -> (usize, &[Piece]) {
    let mut from = 0;
    let mut inner = code;
    while inner.len() > 1
        && inner[0].code.is(b'(')
        && close_of(inner, 0) == Some(inner.len() - 1)
    {
        inner = &inner[1..inner.len() - 1];
        from += 1;
    }
    (from, inner)
}

/// Finds the `?` and the `:` of a choice.
fn ternary(code: &[Piece]) -> Option<(usize, usize)> {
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
