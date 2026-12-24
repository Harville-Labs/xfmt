use crate::{
    code::{Code, word},
    token::Token,
};

use super::{
    Script, Spots, code_at,
    links::{Kind, Links},
    names::Names,
};

/// Attributes that don't hand an item to other code.
const PLAIN: &[&[u8]] = &[
    b"allow",
    b"cfg",
    b"cold",
    b"deprecated",
    b"derive",
    b"doc",
    b"expect",
    b"inline",
    b"must_use",
    b"non_exhaustive",
    b"repr",
    b"track_caller",
    b"warn",
];

/// Where a walk through the items of a file is.
#[derive(Default)]
struct Place {
    depth: usize,
    /// Whether the brackets around it are those of an `impl` without a trait.
    is_in_impl: bool,
    /// Whether an attribute hands the next item to a macro or to other programs.
    is_marked: bool,
}

impl Place {
    fn has_items(&self) -> bool {
        self.depth == 0 || (self.depth == 1 && self.is_in_impl)
    }
}

/// Notes the public items of a Rust file that it doesn't use itself. The compiler reports the
/// others.
pub(super) fn read(script: Script, tokens: &[Token], names: &Names, links: &mut Links) {
    let text = |index: usize| {
        tokens
            .get(index)
            .map_or(&b""[..], |token| token.text(script.source))
    };
    let mut spots = Spots::new(script.source, script.start);
    let mut place = Place::default();
    for (index, token) in tokens.iter().enumerate() {
        let code = token.code();
        if code.opens() {
            place.depth += 1;
            continue;
        }
        if code.closes() {
            place.depth = place.depth.saturating_sub(1);
            if place.depth == 0 && code.is(b'}') {
                place.is_in_impl = false;
            }
            if place.has_items() && code.is(b'}') {
                place.is_marked = false;
            }
            continue;
        }
        if !place.has_items() {
            continue;
        }
        if code.is(b';') {
            place.is_marked = false;
        } else if code.is(b'#') && code_at(tokens, index + 1).is(b'[') {
            place.is_marked |= !PLAIN.contains(&text(index + 2));
        } else if code == word::IMPL && place.depth == 0 && starts_item(tokens, index) {
            place.is_in_impl = !place.is_marked && !has_trait(tokens, index);
        } else if text(index) == b"pub" && !place.is_marked {
            let Some((name, kind)) = item(tokens, index + 1, text) else {
                continue;
            };
            let end = end_of(script.source, tokens, name, kind);
            if names.are_all_within(code_at(tokens, name), name, end) {
                let spot = spots.locate(tokens[name].start());
                links.leave_unused(spot, text(name), kind, true);
            }
        }
    }
}

fn starts_item(tokens: &[Token], index: usize) -> bool {
    let before = index
        .checked_sub(1)
        .map_or(Code::NONE, |at| code_at(tokens, at));
    before == Code::NONE || before == word::UNSAFE || before.is_any(b"};]")
}

/// Whether an `impl` is for a trait, whose methods can be called without their names.
fn has_trait(tokens: &[Token], start: usize) -> bool {
    let is_head = |code: Code| !code.is(b'{') && code != word::IMPL;
    (start + 1..tokens.len())
        .take_while(|&index| is_head(code_at(tokens, index)))
        .any(|index| code_at(tokens, index) == word::FOR && !code_at(tokens, index + 1).is(b'<'))
}

/// The name and the kind of the item after `pub`.
fn item<'a>(
    tokens: &[Token],
    start: usize,
    text: impl Fn(usize) -> &'a [u8],
) -> Option<(usize, Kind)> {
    let mut at = start;
    while matches!(text(at), b"const" | b"async" | b"unsafe")
        && matches!(text(at + 1), b"async" | b"unsafe" | b"fn" | b"trait")
    {
        at += 1;
    }
    let kind = match text(at) {
        b"fn" => Kind::Function,
        b"struct" | b"enum" | b"trait" | b"type" | b"union" => Kind::Type,
        b"const" | b"static" => Kind::Constant,
        _ => return None,
    };
    let name = at + 1 + usize::from(text(at + 1) == b"mut");
    let has_name = code_at(tokens, name).is_word() && !matches!(text(name), b"_" | b"main");
    has_name.then_some((name, kind))
}

/// The first token after an item.
fn end_of(source: &[u8], tokens: &[Token], name: usize, kind: Kind) -> usize {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(name) {
        let code = token.code();
        if code.opens() {
            depth += 1;
        } else if code.closes() {
            if depth <= 1 && code.is(b'}') && kind != Kind::Constant {
                return index + 1;
            }
            depth = depth.saturating_sub(1);
        } else if depth == 0 && (code.is(b';') || token.text(source) == b"pub") {
            return index + 1;
        }
    }
    tokens.len()
}
