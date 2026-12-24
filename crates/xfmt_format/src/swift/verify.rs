//! Checks that two versions of a file have the same tokens, syntax and comments.

use super::{
    gaps::Gaps,
    token::{Kind, Piece, Token},
    tree::Tree,
};
use crate::Unformattable;

pub(super) const FAILED: Unformattable = Unformattable {
    offset: 0,
    reason: "xfmt could not format it without changing what it does. Please report this",
};

#[derive(Clone, Copy)]
pub(super) struct Side<'a> {
    pub source: &'a str,
    pub tree: &'a Tree,
    pub gaps: &'a Gaps,
}

/// The tokens and comments of a file in order, without commas before a `]`.
struct Walk<'a> {
    side: Side<'a>,
    token: usize,
    pieces: &'a [Piece],
    trailing: bool,
}

#[derive(Clone, Copy)]
enum Part<'a> {
    Token(Token, &'a str),
    Comment(&'a str),
}

impl<'a> Walk<'a> {
    fn new(side: Side<'a>) -> Self {
        Self {
            side,
            token: 0,
            pieces: side.gaps.leading(0),
            trailing: false,
        }
    }

    fn is_dropped(&self, token: Token) -> bool {
        token.kind == Kind::Comma
            && self
                .side
                .tree
                .tokens
                .get(self.token + 1)
                .is_some_and(|next| next.kind == Kind::RightSquare)
    }

    fn next(&mut self) -> Option<Part<'a>> {
        loop {
            while let Some((piece, rest)) = self.pieces.split_first() {
                self.pieces = rest;
                if piece.is_comment() {
                    return Some(Part::Comment(piece.text(self.side.source)));
                }
            }
            if self.trailing {
                self.trailing = false;
                self.token += 1;
                self.pieces = self.side.gaps.leading(self.token as u32);
                continue;
            }
            let token = *self.side.tree.tokens.get(self.token)?;
            self.trailing = true;
            self.pieces = self.side.gaps.trailing(self.token as u32);
            if !self.is_dropped(token) {
                return Some(Part::Token(token, token.text(self.side.source)));
            }
        }
    }
}

fn is_same_comment(first: &str, second: &str) -> bool {
    first
        .split('\n')
        .map(str::trim)
        .eq(second.split('\n').map(str::trim))
}

fn string_lines(text: &str) -> Option<impl Iterator<Item = &str>> {
    let closing = text.rsplit('\n').next()?;
    let indent = closing.len() - closing.trim_start_matches([' ', '\t']).len();
    Some(text.split('\n').map(move |line| {
        let blank = line.len() - line.trim_start_matches([' ', '\t']).len();
        &line[indent.min(blank)..]
    }))
}

fn is_same_token(first: (Token, &str), second: (Token, &str)) -> bool {
    if first.0.kind != second.0.kind {
        return false;
    }
    if first.0.kind != Kind::MultilineString {
        return first.1 == second.1;
    }
    match (string_lines(first.1), string_lines(second.1)) {
        (Some(mut first), Some(mut second)) => {
            let opening = |line: Option<&str>| line.map(|line| line.trim().len());
            opening(first.next()) == opening(second.next()) && first.eq(second)
        }
        _ => false,
    }
}

fn is_operator(token: Token) -> bool {
    matches!(token.kind, Kind::BinaryOperator | Kind::Equal | Kind::Arrow)
}

impl Side<'_> {
    pub fn check(self, after: Side) -> Result<(), Unformattable> {
        if self.is_same(after) {
            Ok(())
        } else {
            Err(FAILED)
        }
    }

    fn is_same(self, after: Side) -> bool {
        if !self.tree.has_same_nodes(after.tree) {
            return false;
        }
        let mut first = Walk::new(self);
        let mut second = Walk::new(after);
        loop {
            let is_same = match (first.next(), second.next()) {
                (None, None) => return true,
                (Some(Part::Comment(first)), Some(Part::Comment(second))) => {
                    is_same_comment(first, second)
                }
                (Some(Part::Token(first, text)), Some(Part::Token(second, other))) => {
                    is_same_token((first, text), (second, other))
                }
                (Some(Part::Token(operator, text)), Some(Part::Comment(moved)))
                    if is_operator(operator) =>
                {
                    follows_operator(&mut first, &mut second, moved, (operator, text))
                }
                _ => false,
            };
            if !is_same {
                return false;
            }
        }
    }
}

/// Whether the comments after an operator in one file are the ones before it in the other.
fn follows_operator(
    first: &mut Walk,
    second: &mut Walk,
    moved: &str,
    operator: (Token, &str),
) -> bool {
    let mut moved = moved;
    loop {
        match first.next() {
            Some(Part::Comment(comment)) if is_same_comment(comment, moved) => {}
            _ => return false,
        }
        match second.next() {
            Some(Part::Comment(comment)) => moved = comment,
            Some(Part::Token(token, text)) => return is_same_token(operator, (token, text)),
            None => return false,
        }
    }
}
