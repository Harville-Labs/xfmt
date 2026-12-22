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

const LIMIT: usize = 100;
const INDENT: usize = 4;
const MAX_DEPTH: usize = 16;

/// A statement whose bytes are already what the formatter would write, but for some quotes.
#[derive(Debug, Clone, Copy)]
pub(super) struct Canonical {
    pub(super) head: Head,
    pub(super) end_kind: End,
    /// Where the statement and any comment after it end, without the line break.
    pub(super) end: usize,
    /// The body is `...` on the header's own line.
    pub(super) is_stub: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Statement,
    /// Call arguments or the bases of a class.
    Arguments,
    /// A tuple, a generator or redundant parentheses.
    Group,
    Collection,
    Parameters,
    TypeParameters,
    Index,
}

/// How the colons of a slice are spaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slice {
    None,
    /// Nothing before the colon tells yet.
    Open,
    Tight,
    Loose,
}

#[derive(Debug, Clone, Copy)]
struct Bracket {
    place: Place,
    close: Kind,
    /// Every element is on a line of its own.
    exploded: bool,
    /// Bytes on the line that an exploded bracket starts on, up to the bracket.
    header: u32,
    has_lines: bool,
    /// Several elements share the line after the bracket.
    is_shared: bool,
    /// Its closing bracket is on a line of its own after contents without a last comma.
    is_left: bool,
    /// Bytes in the strings on the lines before this one, where the contents are nothing but
    /// strings that Python joins.
    strings: u32,
    /// The parentheses are needed only around a tuple or part of an expression.
    is_doubtful: bool,
    /// The operand being read follows a unary operator.
    after_unary: bool,
    annotated: bool,
    slice: Slice,
    /// A bound in this slice is more than one token.
    has_long_bound: bool,
    lambdas: u8,
    commas: u16,
    /// Tokens since the last comma or colon.
    tokens: u16,
    /// Whether what came before a bracket in this element lets the bracket hug or explode.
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

/// What a check needs that is worth keeping between statements.
#[derive(Debug)]
pub(super) struct Buffers {
    outer: [Bracket; MAX_DEPTH],
    /// Where single quotes have to become double ones.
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

/// Stands for whatever comes before a string that continues the one on the line above.
const LINE_START: Kind = Kind::Keyword;

struct Reader<'a> {
    source: &'a [u8],
    at: usize,
    line_start: usize,
    /// The first byte on the line after its indentation.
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
    /// An exploded bracket has just closed, so little may follow it.
    after_explosion: bool,
    /// The parentheses just closed are redundant unless an operator follows.
    needs_operator: bool,
    /// The operand being read is a number or a dotted name.
    is_simple_operand: bool,
    /// The operand being read is the right side of a `**` without spaces.
    is_exponent: bool,
    /// Bytes before this line in a bracket whose whole contents took one line of their own.
    /// They have to be too long to share a line.
    joined: Option<usize>,
    hug: bool,
}

/// Reads a statement that starts at `start`, `indent` columns into its line. Returns nothing
/// for a statement that has to change, and for any that this quick check does not cover.
pub(super) fn read(
    source: &[u8],
    start: usize,
    indent: usize,
    hug: bool,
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
