use std::{
    cmp::{Ordering, Reverse},
    iter,
};

use crate::natural::{Zeros, compare};

const CONTROL: &[u8] = b"\0\x01\x02\x03\x04\x05\x06\x07\x08\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f\x7f\t\n\x0b\x0c\r";
/// The order of the Unicode Common Locale Data Repository.
const NAME_SYMBOLS: &[u8] = b" _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
/// An order in which a folder comes before its longer neighbours: `a/b` before `a-b`.
const SOURCE_SYMBOLS: &[u8] = b"/\\?#=&;,@:. _-+*!%$()[]{}<>|^~'\"`";

static NAME_WEIGHTS: [u8; 256] = weights(NAME_SYMBOLS);
static SOURCE_WEIGHTS: [u8; 256] = weights(SOURCE_SYMBOLS);

const fn weights(symbols: &[u8]) -> [u8; 256] {
    let mut weights = [0; 256];
    let mut weight = 0u8;
    let mut index = 0;
    while index < CONTROL.len() {
        weights[CONTROL[index] as usize] = weight;
        weight += 1;
        index += 1;
    }
    index = 0;
    while index < symbols.len() {
        weights[symbols[index] as usize] = weight;
        weight += 1;
        index += 1;
    }
    let mut digit = b'0';
    while digit <= b'9' {
        weights[digit as usize] = weight;
        weight += 1;
        digit += 1;
    }
    let mut letter = b'A';
    while letter <= b'Z' {
        weights[letter as usize] = weight;
        weights[letter.to_ascii_lowercase() as usize] = weight + 1;
        weight += 2;
        letter += 1;
    }
    let mut other = 0x80;
    while other < weights.len() {
        weights[other] = weight;
        weight = weight.saturating_add(1);
        other += 1;
    }
    weights
}

pub(super) fn compare_names(left: &str, right: &str) -> Ordering {
    let weight = |byte: u8| NAME_WEIGHTS[usize::from(byte)];
    compare(left.as_bytes(), right.as_bytes(), Zeros::Counted, weight)
}

fn compare_sources(left: &str, right: &str) -> Ordering {
    let weight = |byte: u8| SOURCE_WEIGHTS[usize::from(byte)];
    compare(left.as_bytes(), right.as_bytes(), Zeros::Counted, weight)
}

/// Where a module comes from, nearest last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    Unknown,
    Url,
    /// `node:fs`
    Protocol,
    Package,
    /// `@/a` or `#a`
    Alias,
    /// `/a`, `../a` or `./a`
    Path,
}

impl Origin {
    fn of(source: &str) -> Self {
        let is_lower =
            |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        match source.as_bytes() {
            [b'@'] | [b'@', b'/', ..] | [b'#' | b'~' | b'$' | b'%', ..] => Self::Alias,
            [b'@', next, ..] if is_lower(*next) => Self::Package,
            [b'/', ..] | b"." | b".." | [b'.', b'/', ..] | [b'.', b'.', b'/', ..] => Self::Path,
            [first, rest @ ..] if is_lower(*first) || *first == b'_' => {
                let is_name = |byte: &u8| is_lower(*byte) || matches!(byte, b'_' | b'.');
                let end = rest.iter().position(|byte| !is_name(byte));
                match end.map(|end| &rest[end..]) {
                    None | Some([b'/', ..]) => Self::Package,
                    Some([b':', b'/', ..]) => Self::Url,
                    Some([b':', next, ..]) if is_lower(*next) || matches!(next, b'@' | b'_') => {
                        Self::Protocol
                    }
                    _ => Self::Unknown,
                }
            }
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step<'a> {
    Root,
    /// Some `..` in a row. More of them lead further away.
    Up(Reverse<usize>),
    Here,
    Into(Name<'a>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Name<'a>(&'a str);

impl Ord for Name<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        compare_sources(self.0, other.0)
    }
}

impl PartialOrd for Name<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn steps(path: &str) -> impl Iterator<Item = Step<'_>> {
    let mut rest = path;
    let mut is_start = true;
    iter::from_fn(move || {
        let was_start = std::mem::take(&mut is_start);
        if was_start && rest.starts_with('/') {
            return Some(Step::Root);
        }
        let mut ups = 0;
        let mut is_here = false;
        loop {
            rest = rest.trim_start_matches('/');
            let (part, after) = rest.split_once('/').unwrap_or((rest, ""));
            match part {
                ".." => ups += 1,
                "." => is_here |= was_start,
                _ if ups > 0 => return Some(Step::Up(Reverse(ups))),
                _ if is_here => return Some(Step::Here),
                "" => return None,
                _ => {
                    rest = after;
                    return Some(Step::Into(Name(part)));
                }
            }
            rest = after;
        }
    })
}

/// The form of an import, in the order that imports of one module are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Form {
    NamespaceType,
    DefaultType,
    NamedType,
    Namespace,
    DefaultNamespace,
    Default,
    DefaultNamed,
    Named,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Key<'a> {
    pub(super) source: &'a str,
    pub(super) has_attributes: bool,
    pub(super) form: Form,
}

impl Key<'_> {
    /// Whether an import can be merged into this one, which comes before it.
    pub(super) fn takes_in(&self, next: &Self) -> bool {
        let is_fitting = matches!(
            (self.form, next.form),
            (Form::Namespace, Form::Default)
                | (
                    Form::Default | Form::DefaultNamed | Form::Named,
                    Form::Named
                )
                | (Form::NamedType, Form::NamedType)
        );
        is_fitting && self.source == next.source && !self.has_attributes && !next.has_attributes
    }
}

impl Ord for Key<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        let origin = Origin::of(self.source);
        origin
            .cmp(&Origin::of(other.source))
            .then_with(|| match origin {
                Origin::Path => steps(self.source).cmp(steps(other.source)),
                _ => Ordering::Equal,
            })
            .then_with(|| compare_sources(self.source, other.source))
            .then_with(|| other.has_attributes.cmp(&self.has_attributes))
            .then_with(|| self.form.cmp(&other.form))
    }
}

impl PartialOrd for Key<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::{Form, Key, NAME_WEIGHTS, SOURCE_WEIGHTS, compare_names};

    #[test]
    fn modules_are_ordered_from_far_to_near() {
        let sources = [
            "https://example.org/a",
            "bun:test",
            "node:test",
            "npm:@scope/a",
            "@scope/a/b",
            "@scope/a-b",
            "a",
            "a/path9",
            "a/path10",
            "#internal",
            "@/internal",
            "/",
            "../..",
            "../../a",
            "..",
            "../a/b",
            "../a-b",
            ".",
            "./a",
        ];
        let key = |source| Key {
            source,
            has_attributes: false,
            form: Form::Named,
        };
        assert!(sources.is_sorted_by(|left, right| key(left) < key(right)));
    }

    #[test]
    fn names_are_ordered_letter_by_letter_with_capitals_first() {
        let names = ["_a", "A", "Ab", "a", "ab", "B", "b2", "b10"];
        assert!(names.is_sorted_by(|left, right| compare_names(left, right).is_lt()));
    }

    #[test]
    fn every_ascii_character_has_its_own_weight() {
        for weights in [&NAME_WEIGHTS, &SOURCE_WEIGHTS] {
            let mut ascii = weights[..128].to_vec();
            ascii.sort_unstable();
            assert!(ascii.into_iter().eq(0..128));
        }
    }
}
