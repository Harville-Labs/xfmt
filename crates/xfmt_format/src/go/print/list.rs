use super::{Blank, Printer, size::ONE_LINE};
use crate::go::{
    token::Kind,
    tree::{Id, List, Node},
};

/// How far apart the lengths of keys can be before their values stop lining up.
const RATIO: f64 = 2.5;
const SHORT: u32 = 40;

/// Where a list stands. A line of 0 isn't known.
#[derive(Clone, Copy)]
pub(super) struct Place {
    /// The line of the token before the list.
    pub(super) before: u32,
    /// The line of the token after the list.
    pub(super) after: u32,
    pub(super) depth: u32,
    /// Whether a comma follows the last item if the closing bracket is on a line of its own.
    pub(super) ends_in_comma: bool,
    pub(super) indents: bool,
}

/// The lengths of the keys that line up so far, for their geometric mean.
#[derive(Clone, Copy, Default)]
struct Lengths {
    sum: f64,
    count: u32,
}

impl Lengths {
    fn add(&mut self, length: u32) {
        self.sum += logarithm(f64::from(length));
        self.count += 1;
    }

    /// Whether a key of this length ends the columns.
    fn ends_columns(self, previous: u32, length: u32) -> bool {
        if previous == 0 || length == 0 {
            return true;
        }
        if self.count == 0 || previous <= SHORT && length <= SHORT {
            return false;
        }
        let mean = exponential(self.sum / f64::from(self.count));
        let ratio = f64::from(length) / mean;
        RATIO * ratio <= 1.0 || RATIO <= ratio
    }
}

/// The rough logarithm to base 2 that gofmt uses.
fn logarithm(value: f64) -> f64 {
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1022;
    let fraction = f64::from_bits(bits & !(0x7ff << 52) | 1022 << 52);
    f64::from(exponent) + 2.0 * (fraction - 1.0)
}

/// The rough power of 2 that gofmt uses.
fn exponential(value: f64) -> f64 {
    let whole = value.floor();
    (1.0 + (value - whole)) * f64::powi(2.0, whole as i32)
}

impl<'a> Printer<'a> {
    pub(super) fn items(&self, list: List) -> &'a [Id] {
        self.tree.items(list)
    }

    /// Writes names or values with commas between them, and keeps the line breaks of the source.
    pub(super) fn list(&mut self, list: List, place: Place) {
        let items = self.items(list);
        let (Some(&first), Some(&last)) = (items.first(), items.last()) else {
            return;
        };
        let line = self.first_line(first);
        if place.before > 0 && place.before == line && line == self.last_line(last) {
            for (index, &item) in items.iter().enumerate() {
                if index > 0 {
                    self.place(self.tree.first(item));
                    self.comma();
                    self.space();
                }
                self.value(item, place.depth);
            }
            return;
        }
        self.long_list(items, place);
    }

    fn long_list(&mut self, items: &[Id], place: Place) {
        let mut indent = place.indents.then_some(Blank::Indent);
        let mut is_indented = false;
        let mut last_break = None;
        let line = self.first_line(items[0]);
        if 0 < place.before && place.before < line && self.break_line(line, 0, indent, true) > 0 {
            indent = None;
            is_indented = true;
            last_break = Some(0);
        }
        let mut lengths = Lengths::default();
        let mut length = 0;
        let mut previous_line = place.before;
        let has_place = place.before > 0 && place.after > 0;
        for (index, &item) in items.iter().enumerate() {
            if self.is_over() {
                return;
            }
            let line = self.first_line(item);
            let previous = length;
            length = if has_place { self.key_size(item) } else { 0 };
            let ends_columns = lengths.ends_columns(previous, length);
            let needs_break = 0 < previous_line && previous_line < line;
            if index > 0 {
                if !needs_break {
                    self.place(self.tree.first(item));
                }
                self.comma();
                let mut needs_space = true;
                if needs_break {
                    let shares_line = last_break.map_or(0, |last| last + 1) < index;
                    let breaks = self.break_line(line, 0, indent, ends_columns || shares_line);
                    if breaks > 0 {
                        indent = None;
                        is_indented = true;
                        last_break = Some(index);
                        needs_space = false;
                    }
                    if breaks > 1 {
                        lengths = Lengths::default();
                    }
                }
                if needs_space {
                    self.space();
                }
            }
            match self.tree.node(item) {
                Node::Pair { key, colon, value }
                    if items.len() > 1 && length > 0 && needs_break =>
                {
                    self.expression(key);
                    self.placed(colon);
                    self.blank(Blank::Column);
                    self.expression(value);
                }
                _ => self.value(item, place.depth),
            }
            if length > 0 {
                lengths.add(length);
            }
            previous_line = line;
        }
        let ends_in_comma =
            place.ends_in_comma && place.after > 0 && self.state.position.line < place.after;
        if ends_in_comma {
            self.comma();
        }
        if is_indented && place.indents {
            self.blank(Blank::Unindent);
        }
        if ends_in_comma {
            self.blank(Blank::Section);
        }
    }

    /// The size of an item, or of its key if it has one. It is 0 if the item takes several lines.
    fn key_size(&mut self, item: Id) -> u32 {
        let size = self.size(item, ONE_LINE);
        if size > ONE_LINE {
            return 0;
        }
        match self.tree.node(item) {
            Node::Pair { key, .. } => self.size(key, ONE_LINE),
            _ => size,
        }
    }

    /// Writes a list whose neighbours don't matter, such as the values of a `return`.
    pub(super) fn loose_list(&mut self, list: List, depth: u32, indents: bool) {
        self.list(
            list,
            Place {
                before: 0,
                after: 0,
                depth,
                ends_in_comma: false,
                indents,
            },
        );
    }

    /// Writes a list between two brackets.
    pub(super) fn enclosed(&mut self, list: List, before: u32, after: u32, depth: u32) {
        self.list(
            list,
            Place {
                before,
                after,
                depth,
                ends_in_comma: true,
                indents: true,
            },
        );
    }

    /// Whether a list of returned values looks better if all of it is indented.
    pub(super) fn indents_all(&self, list: List) -> bool {
        let items = self.items(list);
        let [first, .., last] = items else {
            return false;
        };
        let mut line = self.first_line(*first);
        if line >= self.last_line(*last) {
            return false;
        }
        let mut count = 0;
        for &item in items {
            let (start, end) = (self.first_line(item), self.last_line(item));
            if line < start {
                return true;
            }
            count += u32::from(start < end && !self.is_composite(item));
            line = end;
        }
        count > 1
    }

    /// Whether this is a composite literal or a pointer to one.
    fn is_composite(&self, id: Id) -> bool {
        let id = self.tree.bare(id);
        match self.tree.node(id) {
            Node::Composite { .. } => true,
            Node::Unary(value) => {
                let value = self.tree.bare(value);
                self.kind_of(self.tree.first(id)) == Kind::And
                    && matches!(self.tree.node(value), Node::Composite { .. })
            }
            _ => false,
        }
    }
}
