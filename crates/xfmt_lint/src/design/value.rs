//! Finds the class names in the code that puts them together.

use std::{collections::HashMap, ops::Range};

use crate::code::word;

use super::{
    pieces::{Lexer, Piece, close_of, hole_end, split_entry},
    shape::{Shape, Shaper, takes_classes},
};

const DEEPEST: usize = 24;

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

    fn text(&self, piece: &Piece) -> &'a [u8] {
        self.shaper().text(piece)
    }

    fn shaper(&self) -> Shaper<'a> {
        Shaper {
            source: self.source,
        }
    }

    fn shape(&self, code: &[Piece]) -> Shape<'a> {
        self.shaper().shape(code)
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
                    let edge = |at| {
                        if is_space(at) {
                            Edge::Space
                        } else {
                            Edge::Letters
                        }
                    };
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

    /// Reads the calls in a script that join class names.
    pub(super) fn calls(&mut self, code: &[Piece]) {
        for at in 0..code.len() {
            let name = self.text(&code[at]);
            let is_known = takes_classes(name);
            let is_member =
                at > 0 && (code[at - 1].code.is(b'.') || code[at - 1].code == word::FUNCTION);
            if !is_known || is_member || !code.get(at + 1).is_some_and(|next| next.code.is(b'(')) {
                continue;
            }
            if let Some(close) = close_of(code, at + 1) {
                self.value(&code[at..=close], Mode::Keys, Touching::default());
            }
        }
    }
}
