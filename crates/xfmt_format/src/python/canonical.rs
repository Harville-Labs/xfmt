mod brackets;
mod lines;
mod spaces;

use super::{
    head::Head,
    lex::{BLANK, CLASS, DIGIT, End, QUOTE, WORD},
    literals,
    token::Kind,
    words::Word,
};
use crate::Widths;

const MAX_DEPTH: usize = 16;

#[derive(Debug, Clone, Copy)]
pub(super) struct Canonical {
    pub(super) head: Head,
    pub(super) end_kind: End,
    pub(super) end: usize,
    pub(super) is_stub: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Statement,
    Arguments,
    Group,
    Collection,
    Parameters,
    TypeParameters,
    Index,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slice {
    None,
    Open,
    Tight,
    Loose,
}

#[derive(Debug, Clone, Copy)]
struct Bracket {
    place: Place,
    close: Kind,
    exploded: bool,
    header: u32,
    has_lines: bool,
    is_shared: bool,
    is_left: bool,
    strings: u32,
    is_doubtful: bool,
    after_unary: bool,
    annotated: bool,
    slice: Slice,
    has_long_bound: bool,
    lambdas: u8,
    commas: u16,
    tokens: u16,
    simple: bool,
}

impl Bracket {
    const fn at(place: Place, close: Kind) -> Self {
        Self {
            place,
            close,
            exploded: false,
            header: 0,
            has_lines: false,
            is_shared: false,
            is_left: false,
            strings: 0,
            is_doubtful: false,
            after_unary: false,
            annotated: false,
            slice: Slice::None,
            has_long_bound: false,
            lambdas: 0,
            commas: 0,
            tokens: 0,
            simple: true,
        }
    }
}

#[derive(Debug)]
pub(super) struct Buffers {
    outer: [Bracket; MAX_DEPTH],
    pub(super) quotes: Vec<usize>,
}

impl Default for Buffers {
    fn default() -> Self {
        Self {
            outer: [Bracket::at(Place::Statement, Kind::End); MAX_DEPTH],
            quotes: Vec::new(),
        }
    }
}

const LINE_START: Kind = Kind::Keyword;

struct Reader<'a> {
    source: &'a [u8],
    at: usize,
    line_start: usize,
    first: usize,
    indent: usize,
    buffers: &'a mut Buffers,
    depth: usize,
    current: Bracket,
    head: Head,
    previous: Kind,
    previous_unary: bool,
    assign_spaced: bool,
    count: u32,
    after_explosion: bool,
    needs_operator: bool,
    is_simple_operand: bool,
    is_exponent: bool,
    joined: Option<usize>,
    widths: Widths,
    hug: bool,
}

pub(super) fn read(
    source: &[u8],
    start: usize,
    indent: usize,
    (widths, hug): (Widths, bool),
    buffers: &mut Buffers,
) -> Option<Canonical> {
    buffers.quotes.clear();
    let mut reader = Reader {
        source,
        at: start,
        line_start: start - indent,
        first: start,
        indent,
        buffers,
        depth: 0,
        current: Bracket::at(Place::Statement, Kind::End),
        head: Head::Expression,
        previous: Kind::End,
        previous_unary: false,
        assign_spaced: false,
        count: 0,
        after_explosion: false,
        needs_operator: false,
        is_simple_operand: false,
        is_exponent: false,
        joined: None,
        widths,
        hug,
    };
    reader.statement()
}

impl Reader<'_> {
    fn byte(&self, at: usize) -> u8 {
        self.source.get(at).copied().unwrap_or(b'\n')
    }

    fn statement(&mut self) -> Option<Canonical> {
        loop {
            let mut start = self.at;
            let mut byte = self.byte(start);
            let spaced = byte == b' ';
            if spaced {
                start += 1;
                byte = self.byte(start);
                if CLASS[usize::from(byte)] == BLANK {
                    let end = self.comment_after(start - 1)?;
                    if self.joined.is_some() {
                        return None;
                    }
                    if self.depth == 0 {
                        return self.end(end);
                    }
                    if self.previous != Kind::Comma {
                        return None;
                    }
                    self.newline(end)?;
                    continue;
                }
            }
            let class = CLASS[usize::from(byte)];
            let kind = match class {
                WORD => self.word(start)?,
                DIGIT => {
                    self.at = literals::number_end(self.source, start)?;
                    Kind::Number
                }
                QUOTE => {
                    self.string(start, start)?;
                    Kind::String
                }
                _ if byte == b'\n' => {
                    if spaced {
                        return None;
                    }
                    if self.depth == 0 {
                        return self.end(start);
                    }
                    self.newline(start)?;
                    continue;
                }
                _ => {
                    let (kind, length) =
                        Kind::of_operator(byte, self.byte(start + 1), self.byte(start + 2))?;
                    self.at = start + length;
                    kind
                }
            };
            let starts_line = start == self.first;
            if self.space_before(kind, spaced)? != spaced && !starts_line {
                return None;
            }
            self.count += 1;
            if kind == Kind::Colon
                && self.depth == 0
                && self.current.annotated
                && self.head.is_compound()
            {
                return self.header_end();
            }
        }
    }

    fn string(&mut self, start: usize, quote: usize) -> Option<()> {
        self.at = literals::string_end(self.source, start, quote)?;
        if self.source[quote] == b'\'' {
            self.buffers.quotes.extend([quote, self.at - 1]);
        }
        Some(())
    }

    fn word(&mut self, start: usize) -> Option<Kind> {
        let word = Word::at(self.source, start);
        let end = word.end;
        let length = end - start;
        if length <= 2 && CLASS[usize::from(self.byte(end))] == QUOTE {
            self.string(start, end)?;
            return Some(Kind::String);
        }
        self.at = end;
        if self.count == 0 {
            self.head = word.head();
            if matches!(self.head, Head::Match | Head::Case | Head::TypeAlias) {
                return None;
            }
        } else if self.count == 1 && self.head == Head::Async {
            self.head = word.head();
        }
        Some(word.kind())
    }
}
