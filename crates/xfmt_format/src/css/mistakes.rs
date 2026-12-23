use std::{collections::HashSet, sync::LazyLock};

use super::{
    BYTE_ORDER_MARK,
    lex::{Kind, Lexer, name_end},
    statement::{End, PieceKind, Sheet},
    words,
};
use crate::{Unformattable, mistakes::Mistake};

static PROPERTIES: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| include_str!("properties.txt").lines().collect());

/// Shorthands, and the properties that each of them sets again.
const SHORTHANDS: &[(&str, &[&str])] = &[
    ("animation", &["animation-"]),
    ("background", &["background-"]),
    ("border", &["border-"]),
    ("columns", &["column-count", "column-width"]),
    ("flex", &["flex-basis", "flex-grow", "flex-shrink"]),
    ("flex-flow", &["flex-direction", "flex-wrap"]),
    (
        "font",
        &[
            "font-family",
            "font-size",
            "font-stretch",
            "font-style",
            "font-weight",
            "line-height",
        ],
    ),
    ("gap", &["column-gap", "row-gap"]),
    ("inset", &["bottom", "left", "right", "top"]),
    ("list-style", &["list-style-"]),
    (
        "margin",
        &["margin-bottom", "margin-left", "margin-right", "margin-top"],
    ),
    (
        "outline",
        &["outline-color", "outline-style", "outline-width"],
    ),
    ("overflow", &["overflow-x", "overflow-y"]),
    (
        "padding",
        &[
            "padding-bottom",
            "padding-left",
            "padding-right",
            "padding-top",
        ],
    ),
    ("transition", &["transition-"]),
];
/// What starts like a part of a shorthand and isn't one.
const NOT_PARTS: &[&str] = &[
    "animation-composition",
    "animation-range",
    "animation-timeline",
    "animation-trigger",
    "background-blend-mode",
    "border-collapse",
    "border-radius",
    "border-spacing",
    "transition-behavior",
];

#[derive(Debug, Clone, Copy)]
struct Declaration<'a> {
    name: &'a [u8],
    value: &'a [u8],
    offset: usize,
    /// Its place among the statements of its block.
    index: usize,
}

struct Block {
    offset: usize,
    first: usize,
    statements: usize,
    is_empty: bool,
    is_rule: bool,
    /// Whether an empty one does nothing.
    needs_content: bool,
}

/// Reports what browsers skip or never use.
pub(crate) fn find_mistakes<R: FnMut(Mistake, usize)>(
    source: &[u8],
    report: &mut R,
) -> Result<(), Unformattable> {
    let mut sheet = Sheet {
        source,
        at: if source.starts_with(BYTE_ORDER_MARK) {
            BYTE_ORDER_MARK.len()
        } else {
            0
        },
        depth: 0,
    };
    let mut blocks: Vec<Block> = Vec::new();
    let mut declarations: Vec<Declaration> = Vec::new();
    let mut order: Vec<usize> = Vec::new();
    while let Some(piece) = sheet.next()? {
        let index = blocks.last_mut().map_or(0, |block| {
            block.is_empty &= piece.kind == PieceKind::Close;
            block.statements += usize::from(piece.kind != PieceKind::Comment);
            block.statements
        });
        match piece.kind {
            PieceKind::Comment => {}
            PieceKind::Statement(End::Block) => {
                let at_name = piece
                    .text
                    .starts_with(b"@")
                    .then(|| &piece.text[1..name_end(piece.text, 1)]);
                let is_condition = matches!(at_name, Some(b"media" | b"supports" | b"container"));
                let is_nested = blocks.last().is_some_and(|block| block.is_rule);
                blocks.push(Block {
                    offset: piece.start,
                    first: declarations.len(),
                    statements: 0,
                    is_empty: true,
                    is_rule: at_name.is_none() || (is_condition && is_nested),
                    needs_content: at_name.is_none() || is_condition,
                });
            }
            PieceKind::Statement(_) => {
                let colon = piece.text.iter().position(|&byte| byte == b':');
                let Some(colon) = colon.filter(|_| !piece.text.starts_with(b"@")) else {
                    continue;
                };
                let declaration = Declaration {
                    name: piece.text[..colon].trim_ascii_end(),
                    value: piece.text[colon + 1..].trim_ascii_start(),
                    offset: piece.start,
                    index,
                };
                let is_in_rule = blocks.last().is_some_and(|block| block.is_rule);
                if is_in_rule && is_unknown(declaration.name) {
                    report(Mistake::UnknownProperty, piece.start);
                }
                check_value(source, &declaration, piece.start + piece.text.len(), report);
                declarations.push(declaration);
            }
            PieceKind::Close => {
                let Some(block) = blocks.pop() else { continue };
                if block.is_empty && block.needs_content {
                    report(Mistake::EmptyRule, block.offset);
                }
                find_twins(&declarations[block.first..], &mut order, report);
                find_overridden(&declarations[block.first..], report);
                declarations.truncate(block.first);
            }
        }
    }
    Ok(())
}

fn is_unknown(name: &[u8]) -> bool {
    let is_plain = |byte: &u8| byte.is_ascii_alphabetic() || *byte == b'-';
    if !name.first().is_some_and(u8::is_ascii_alphabetic) || !name.iter().all(is_plain) {
        return false;
    }
    let name = String::from_utf8_lossy(name);
    !PROPERTIES.contains(name.as_ref()) && !PROPERTIES.contains(name.to_ascii_lowercase().as_str())
}

/// Reports colors and units that no browser knows, which make it skip the declaration.
fn check_value<R: FnMut(Mistake, usize)>(
    source: &[u8],
    declaration: &Declaration,
    end: usize,
    report: &mut R,
) {
    let value = declaration.value;
    if declaration.name.starts_with(b"--") || value.get(..7) == Some(b"progid:") {
        return;
    }
    let mut lexer = Lexer::new(source, end - value.len(), end);
    while let Some(token) = lexer.next() {
        let text = token.text(source);
        let is_escaped = text.contains(&b'\\');
        match token.kind {
            Kind::Hash if !words::is_color(text) && !is_escaped => {
                report(Mistake::InvalidColor, token.start);
            }
            Kind::Number if !is_escaped && !words::has_known_unit(text) => {
                report(Mistake::UnknownUnit, token.start);
            }
            _ => {}
        }
    }
}

/// Reports a property that is set twice, unless one value looks like a fallback for the other.
fn find_twins<R: FnMut(Mistake, usize)>(
    declarations: &[Declaration],
    order: &mut Vec<usize>,
    report: &mut R,
) {
    order.clear();
    order.extend(0..declarations.len());
    order.sort_by(|&left, &right| declarations[left].name.cmp(declarations[right].name));
    for pair in order.windows(2) {
        let (first, second) = (&declarations[pair[0]], &declarations[pair[1]]);
        if first.name == second.name && !is_fallback(first, second) {
            report(Mistake::DuplicateProperty, second.offset);
        }
    }
}

fn is_fallback(first: &Declaration, second: &Declaration) -> bool {
    if first.name == b"src" {
        return true;
    }
    let values = [first.value, second.value].map(without_importance);
    if values[0] == values[1] {
        return false;
    }
    if first.name.starts_with(b"--") {
        return values.iter().any(|value| value.starts_with(b"--"));
    }
    if second.index == first.index + 1 {
        return !values.iter().all(|value| is_plain(value));
    }
    values.iter().any(|value| {
        let mut lexer = Lexer::new(value, 0, value.len());
        std::iter::from_fn(|| lexer.next()).any(|token| {
            let text = token.text(value);
            let is_prefixed = matches!(text, [b'-', b'a'..=b'z', ..]);
            token.kind == Kind::Word && (is_prefixed || text == b"box")
        })
    })
}

fn without_importance(value: &[u8]) -> &[u8] {
    value
        .strip_suffix(b"important")
        .and_then(|value| value.trim_ascii_end().strip_suffix(b"!"))
        .map_or(value, <[u8]>::trim_ascii_end)
}

/// Whether every browser has always read a value.
fn is_plain(value: &[u8]) -> bool {
    let mut lexer = Lexer::new(value, 0, value.len());
    std::iter::from_fn(|| lexer.next()).all(|token| {
        let text = token.text(value);
        match token.kind {
            Kind::Number => {
                let (_, unit) = words::split_number(text);
                matches!(unit, b"" | b"px" | b"em" | b"%" | b"s" | b"ms")
            }
            Kind::Hash => matches!(text.len(), 4 | 7),
            _ => false,
        }
    })
}

/// Reports a property that a shorthand after it sets again.
fn find_overridden<R: FnMut(Mistake, usize)>(declarations: &[Declaration], report: &mut R) {
    let is_important = |declaration: &Declaration| declaration.value.ends_with(b"important");
    for &(shorthand, parts) in SHORTHANDS {
        let is_shorthand = |declaration: &&Declaration| declaration.name == shorthand.as_bytes();
        let Some(last) = declarations.iter().rfind(is_shorthand) else {
            continue;
        };
        for declaration in declarations {
            if declaration.index >= last.index {
                break;
            }
            let is_part = parts.iter().any(|part| {
                let part = part.as_bytes();
                declaration.name == part
                    || (part.ends_with(b"-") && declaration.name.starts_with(part))
            });
            let is_other = NOT_PARTS
                .iter()
                .any(|name| declaration.name == name.as_bytes())
                || declaration.name.ends_with(b"-radius");
            if is_part && !is_other && (is_important(last) || !is_important(declaration)) {
                report(Mistake::OverriddenProperty, declaration.offset);
            }
        }
    }
}
