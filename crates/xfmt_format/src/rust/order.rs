//! The order that imports and modules are sorted in.

use std::cmp::Ordering;

/// One part of a path that is imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Segment<'a> {
    SelfValue(Option<&'a [u8]>),
    Super,
    Crate,
    Name(&'a [u8], Option<&'a [u8]>),
    Glob,
    List(Vec<Path<'a>>),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Path<'a> {
    pub(super) is_global: bool,
    pub(super) segments: Vec<Segment<'a>>,
}

impl Segment<'_> {
    fn rank(&self) -> u8 {
        match self {
            Self::SelfValue(_) => 0,
            Self::Super => 1,
            Self::Crate => 2,
            Self::Name(..) => 3,
            Self::Glob => 4,
            Self::List(_) => 5,
        }
    }

    fn compare(&self, other: &Self, uses_alias: bool) -> Ordering {
        match (self, other) {
            (Self::SelfValue(a), Self::SelfValue(b)) if uses_alias => by_alias(*a, *b),
            (Self::Name(a, a_alias), Self::Name(b, b_alias)) => {
                let order = by_version(without_raw(a), without_raw(b));
                if uses_alias {
                    order.then_with(|| by_alias(*a_alias, *b_alias))
                } else {
                    order
                }
            }
            (Self::List(a), Self::List(b)) => {
                let orders = a.iter().zip(b).map(|(a, b)| a.compare(b));
                let order = orders.into_iter().find(|order| order.is_ne());
                order.unwrap_or_else(|| a.len().cmp(&b.len()))
            }
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

impl Path<'_> {
    pub(super) fn compare(&self, other: &Self) -> Ordering {
        for (a, b) in self.segments.iter().zip(&other.segments) {
            let order = a.compare(b, true);
            if order.is_ne() && a.compare(b, false).is_ne() {
                return order;
            }
        }
        self.segments.len().cmp(&other.segments.len())
    }
}

fn by_alias(a: Option<&[u8]>, b: Option<&[u8]>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => by_version(without_raw(a), without_raw(b)),
        _ => a.is_some().cmp(&b.is_some()),
    }
}

fn without_raw(name: &[u8]) -> &[u8] {
    name.strip_prefix(b"r#").unwrap_or(name)
}

/// Compares names with the numbers in them by value, and `_` before anything else.
pub(super) fn by_version(a: &[u8], b: &[u8]) -> Ordering {
    let (mut a, mut b) = (a, b);
    let mut zeros = Ordering::Equal;
    loop {
        let (Some(&first), Some(&second)) = (a.first(), b.first()) else {
            return a.len().cmp(&b.len()).then(zeros);
        };
        if first == b'_' || second == b'_' {
            if first != second {
                return if first == b'_' {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
            }
            (a, b) = (&a[1..], &b[1..]);
            continue;
        }
        let (first, rest_of_a) = chunk(a);
        let (second, rest_of_b) = chunk(b);
        let order = if first[0].is_ascii_digit() && second[0].is_ascii_digit() {
            let value = |digits: &[u8]| {
                let zeros = digits.iter().take_while(|&&digit| digit == b'0').count();
                (digits.len() - zeros, zeros)
            };
            let ((a_length, a_zeros), (b_length, b_zeros)) = (value(first), value(second));
            if zeros.is_eq() {
                zeros = b_zeros.cmp(&a_zeros);
            }
            a_length
                .cmp(&b_length)
                .then_with(|| first[a_zeros..].cmp(&second[b_zeros..]))
        } else {
            first.cmp(second)
        };
        if order.is_ne() {
            return order;
        }
        (a, b) = (rest_of_a, rest_of_b);
    }
}

/// Splits off the digits, or the other characters, that a name starts with.
fn chunk(name: &[u8]) -> (&[u8], &[u8]) {
    let is_number = name[0].is_ascii_digit();
    let ends = |byte: &u8| *byte == b'_' || byte.is_ascii_digit() != is_number;
    name.split_at(name.iter().position(ends).unwrap_or(name.len()))
}
