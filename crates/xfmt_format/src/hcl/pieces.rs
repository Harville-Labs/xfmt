use super::{File, Item, ItemKind, layout::ends_line, token::Kind};

/// A token to write, and how many spaces come before it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Piece<'a> {
    pub(super) kind: Kind,
    pub(super) text: &'a [u8],
    pub(super) spaces: usize,
}

const fn fixed(kind: Kind, text: &'static [u8]) -> Piece<'static> {
    Piece {
        kind,
        text,
        spaces: 0,
    }
}

const OPEN: Piece = fixed(Kind::OpenParen, b"(");
const CLOSE: Piece = fixed(Kind::CloseParen, b")");

/// Lists the tokens of a file as they will be written. Only Terraform gets newer spellings.
pub(super) fn of<'a>(file: &File, source: &'a [u8], is_terraform: bool) -> Vec<Piece<'a>> {
    let piece = |index: usize| {
        let token = &file.tokens[index];
        Piece {
            kind: token.kind,
            text: token.text(source),
            spaces: 0,
        }
    };
    let mut pieces = Vec::with_capacity(file.tokens.len() + 8);
    let mut at = 0;
    if is_terraform {
        for item in &file.items {
            match item.kind {
                ItemKind::Attribute => {
                    pieces.extend((at..item.open).map(piece));
                    let value: Vec<Piece> = (item.open..item.end).map(piece).collect();
                    if is_type_of_variable(file, source, item) {
                        push_type(&value, &mut pieces);
                    } else {
                        push_value(&value, &mut pieces);
                    }
                    at = item.end;
                }
                ItemKind::Block => {
                    pieces.extend((at..=item.name).map(piece));
                    push_labels((item.name + 1..item.open).map(piece), &mut pieces);
                    at = item.open;
                }
            }
        }
    }
    pieces.extend((at..file.tokens.len()).map(piece));
    pieces
}

pub(super) fn is_type_of_variable(file: &File, source: &[u8], item: &Item) -> bool {
    let name = |item: &Item| file.tokens[item.name].text(source);
    let parent = item.parent.map(|parent| &file.items[parent]);
    name(item) == b"type"
        && parent.is_some_and(|parent| parent.parent.is_none() && name(parent) == b"variable")
}

fn push_labels<'a>(labels: impl Iterator<Item = Piece<'a>>, pieces: &mut Vec<Piece<'a>>) {
    let mut is_quoted = false;
    for label in labels {
        if label.kind == Kind::Name && !is_quoted {
            pieces.push(fixed(Kind::OpenQuote, b"\""));
            pieces.push(Piece {
                kind: Kind::Text,
                ..label
            });
            pieces.push(fixed(Kind::CloseQuote, b"\""));
            continue;
        }
        is_quoted = label.kind == Kind::OpenQuote;
        pieces.push(label);
    }
}

/// Writes the type of a variable. Before Terraform 0.12, it was in quotes.
fn push_type<'a>(value: &[Piece<'a>], pieces: &mut Vec<Piece<'a>>) {
    let name = |text| fixed(Kind::Name, text);
    match value {
        [open, text, _] if open.kind == Kind::OpenQuote => match text.text {
            b"string" => pieces.push(name(b"string")),
            b"list" => pieces.extend([name(b"list"), OPEN, name(b"string"), CLOSE]),
            b"map" => pieces.extend([name(b"map"), OPEN, name(b"string"), CLOSE]),
            _ => pieces.extend_from_slice(value),
        },
        [word] if [&b"list"[..], b"map", b"set"].contains(&word.text) => {
            pieces.extend([*word, OPEN, name(b"any"), CLOSE]);
        }
        _ => pieces.extend_from_slice(value),
    }
}

/// Writes a value, without the quotes in `"${value}"`.
fn push_value<'a>(value: &[Piece<'a>], pieces: &mut Vec<Piece<'a>>) {
    let mut inside = value;
    while let Some(next) = only_template(inside) {
        inside = without_line_breaks(next);
    }
    let is_changed = inside.len() < value.len();
    let has_line_break = inside
        .iter()
        .any(|piece| piece.kind == Kind::Newline || piece.text.ends_with(b"\n") && piece.kind == Kind::Comment);
    if is_changed && has_line_break && !is_in_parens(inside) {
        pieces.push(OPEN);
        pieces.extend_from_slice(inside);
        pieces.push(CLOSE);
    } else {
        pieces.extend_from_slice(inside);
    }
}

/// Whether the first parenthesis is closed by the last one.
pub(super) fn is_in_parens(value: &[Piece]) -> bool {
    let mut depth = 0;
    let closes_early = value.split_last().is_none_or(|(_, before)| {
        before.iter().any(|piece| {
            depth += piece.kind.bracket_change();
            depth <= 0
        })
    });
    !closes_early && value[0].kind == Kind::OpenParen
}

/// Returns the value in a string that is nothing else, as in `"${value}"`.
pub(super) fn only_template<'a, 'b>(value: &'b [Piece<'a>]) -> Option<&'b [Piece<'a>]> {
    let [quote, open, inside @ .., close, _] = value else {
        return None;
    };
    let has_shape = quote.kind == Kind::OpenQuote
        && open.kind == Kind::OpenTemplate
        && close.kind == Kind::CloseTemplate;
    if !has_shape || inside.is_empty() {
        return None;
    }
    let mut quotes = 0usize;
    for piece in inside {
        match piece.kind {
            Kind::OpenQuote => quotes += 1,
            Kind::CloseQuote => quotes = quotes.saturating_sub(1),
            Kind::OpenTemplate | Kind::OpenDirective | Kind::CloseTemplate if quotes == 0 => {
                return None;
            }
            _ => {}
        }
    }
    Some(inside)
}

pub(super) fn without_line_breaks<'a, 'b>(mut value: &'b [Piece<'a>]) -> &'b [Piece<'a>] {
    while let [first, rest @ ..] = value
        && first.kind == Kind::Newline
    {
        value = rest;
    }
    while let [rest @ .., last] = value
        && last.kind == Kind::Newline
    {
        value = rest;
    }
    value
}

/// Removes the blank lines around the file, and ends its last line.
pub(super) fn settle_blank_lines(pieces: &mut Vec<Piece>) {
    let is_blank = |piece: &Piece| piece.kind == Kind::Newline;
    while pieces.last().is_some_and(is_blank) {
        pieces.pop();
    }
    let blanks = pieces.iter().take_while(|piece| is_blank(piece)).count();
    pieces.drain(..blanks);
    if pieces.last().is_some_and(|last| !ends_line(last)) {
        pieces.push(fixed(Kind::Newline, b"\n"));
    }
}
