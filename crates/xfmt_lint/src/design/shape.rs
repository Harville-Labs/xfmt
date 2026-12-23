//! What an expression is made of.

use std::ops::Range;

use crate::code::Code;

use super::pieces::{Piece, close_of, split_at, ternary, top_level, without_parentheses};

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

/// What an expression is made of. The ranges are places in its tokens, or in the file for text.
pub(super) enum Shape<'a> {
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
            ranges
                .map(|range| range.start + by..range.end + by)
                .collect()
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

/// The code of a file, which its tokens are places in.
#[derive(Clone, Copy)]
pub(super) struct Shaper<'a> {
    pub(super) source: &'a [u8],
}

impl<'a> Shaper<'a> {
    pub(super) fn text(self, piece: &Piece) -> &'a [u8] {
        &self.source[piece.start..piece.end]
    }

    pub(super) fn shape(self, code: &[Piece]) -> Shape<'a> {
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
            let right = and + 2..code.len();
            return Shape::Choice(all(vec![right]));
        }
        let terms = split_at(code, b'+');
        if terms.len() > 1 {
            return Shape::Sum(all(terms));
        }
        self.single(code, from)
    }

    /// The shape of an expression without operators, which starts at `from` in a larger one.
    fn single(self, code: &[Piece], from: usize) -> Shape<'a> {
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
        self,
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
}

/// Whether a call of this name has class names in its arguments.
pub(super) fn takes_classes(name: &[u8]) -> bool {
    JOINERS.contains(&name) || VARIANTS.contains(&name)
}
