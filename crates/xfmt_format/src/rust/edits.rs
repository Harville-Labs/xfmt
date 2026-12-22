//! The ways in which the formatted text may differ from the source.

use super::{
    token::{Kind, Token},
    verify::{Side, Walk},
};

impl Walk<'_, '_> {
    /// Whether the source has this bracket and the text does not, though a bracket of the same
    /// kind comes next in the text.
    pub(super) fn is_dropped_anyway(&self, kind: Kind, index: usize) -> bool {
        if self.in_macro() {
            return false;
        }
        match kind {
            Kind::OpenBrace => {
                self.starts_body() && self.count_run(kind, index) > self.text_run(b'{')
            }
            Kind::OpenParen => {
                self.count_run(kind, index) > self.text_run(b'(')
                    && self.may_be_group(index)
                    && self.is_doubled(index)
            }
            Kind::CloseBrace | Kind::CloseParen => {
                self.open.last().is_some_and(|top| top.side != Side::Both)
            }
            _ => false,
        }
    }

    /// Counts how often the token comes in a row, with no comments between.
    fn count_run(&self, kind: Kind, index: usize) -> usize {
        let comments = self.v.tokens[index].comments;
        let is_same = |token: &&Token| token.kind == kind && token.comments == comments;
        self.v.tokens[index..].iter().take_while(is_same).count()
    }

    fn text_run(&self, bracket: u8) -> usize {
        let rest = self.v.text[self.at..].iter();
        let is_same = |byte: &&u8| **byte == bracket || byte.is_ascii_whitespace();
        rest.take_while(is_same)
            .filter(|&&byte| byte == bracket)
            .count()
    }

    /// Whether a parenthesis here holds one expression. After `>>` it can also hold arguments, and
    /// then it matters whether there is a comma.
    fn may_be_group(&self, index: usize) -> bool {
        let follows_shift = self.previous == Kind::Gt && self.before_previous == Kind::Gt;
        let ends = |token: &Token| matches!(token.kind, Kind::Comma | Kind::CloseParen);
        let next = || self.v.tokens[index..].iter().find(|token| ends(token));
        self.starts_group()
            || follows_shift && next().is_some_and(|token| token.kind == Kind::CloseParen)
    }

    /// Whether this parenthesis holds nothing but another pair of them.
    fn is_doubled(&self, index: usize) -> bool {
        let mut depth = 0;
        for at in index + 1..self.v.tokens.len() {
            let kind = self.v.tokens[at].kind;
            if kind.is_open() {
                depth += 1;
            } else if kind.is_close() {
                depth -= 1;
            }
            if depth <= 0 {
                return self.v.tokens[index + 1].kind == Kind::OpenParen
                    && self.v.tokens[at + 1].kind == Kind::CloseParen;
            }
        }
        false
    }

    /// Whether a macro call is around this place. A macro can see each of its tokens, so none
    /// may change.
    pub(super) fn in_macro(&self) -> bool {
        self.open.last().is_some_and(|top| top.is_macro)
    }

    /// Whether the statement that just ended has the value `()` with or without a semicolon, or
    /// is an item.
    fn may_lose_semicolon(&self) -> bool {
        let statement = self.open.last().map(|top| top.statement);
        let has_value = matches!(
            statement,
            Some(Kind::Loop | Kind::If | Kind::Match | Kind::OpenBrace | Kind::Lifetime)
        );
        self.previous != Kind::CloseBrace || !has_value
    }

    fn drops(&mut self, kind: Kind) -> usize {
        self.advance(kind);
        1
    }

    /// Whether the source may have this token when the text does not.
    pub(super) fn dropped(&mut self, kind: Kind, next: Kind, index: usize) -> Option<usize> {
        if self.in_macro() {
            return None;
        }
        let top = self.open.last().copied();
        let ends_head = matches!(next, Kind::OpenBrace | Kind::Semi | Kind::Eq | Kind::Where);
        match kind {
            Kind::Comma if next == Kind::Or && self.peek() != b'|' => None,
            Kind::Comma if self.may_change_comma(next) => Some(self.drops(kind)),
            Kind::Semi
                if matches!(
                    self.previous,
                    Kind::CloseBrace | Kind::Semi | Kind::OpenBrace
                ) && self.may_lose_semicolon() =>
            {
                Some(1)
            }
            Kind::OpenBrace if self.starts_body() => {
                self.push(kind, Side::Dropped, 0, index);
                self.previous = Kind::FatArrow;
                Some(1)
            }
            Kind::OpenParen if self.may_be_group(index) && self.is_doubled(index) => {
                self.push(kind, Side::Dropped, 0, index);
                Some(1)
            }
            Kind::CloseBrace | Kind::CloseParen
                if top.is_some_and(|top| top.side == Side::Dropped) =>
            {
                let ends = kind == Kind::CloseParen || ends_body(next) || self.peek() == b',';
                if !ends {
                    return None;
                }
                self.open.pop();
                Some(self.drops(kind))
            }
            Kind::PathSep if matches!(next, Kind::Lt | Kind::OpenParen) => Some(1),
            Kind::Lt if next == Kind::Gt => Some(2),
            Kind::Or
                if matches!(
                    self.previous,
                    Kind::OpenBrace
                        | Kind::CloseBrace
                        | Kind::Comma
                        | Kind::OpenParen
                        | Kind::OpenBracket
                        | Kind::CloseBracket
                        | Kind::Let
                        | Kind::For
                        | Kind::OuterDoc
                ) =>
            {
                Some(1)
            }
            Kind::Where | Kind::Colon if ends_head => Some(1),
            Kind::In if self.previous == Kind::OpenParen => Some(1),
            Kind::OpenParen if self.peek() == b'[' && self.previous == Kind::Not => {
                let is_vec = self.v.tokens[index - 2].text(self.v.source) == b"vec";
                if !is_vec {
                    return None;
                }
                self.push(kind, Side::Both, b']', index);
                self.advance(kind);
                self.accept(1, b'[')?;
                Some(1)
            }
            Kind::CloseParen if top.is_some_and(|top| top.close == b']') && self.peek() == b']' => {
                self.open.pop();
                self.advance(kind);
                self.accept(1, b']')?;
                Some(1)
            }
            Kind::CloseParen => self.joined_derives(index),
            _ => None,
        }
    }

    /// Reads past `)] #[derive(` where two lists became one.
    fn joined_derives(&mut self, index: usize) -> Option<usize> {
        let kinds = [
            Kind::CloseParen,
            Kind::CloseBracket,
            Kind::Pound,
            Kind::OpenBracket,
            Kind::Name,
            Kind::OpenParen,
        ];
        let tokens = self.v.tokens.get(index..index + kinds.len())?;
        let is_joined = tokens
            .iter()
            .zip(kinds)
            .all(|(token, kind)| token.kind == kind)
            && tokens[4].text(self.v.source) == b"derive";
        if !is_joined {
            return None;
        }
        if self.peek() == b',' {
            self.accept(1, b',')?;
        }
        Some(kinds.len())
    }

    /// Whether a comma before `next` can come or go without changing anything.
    fn may_change_comma(&self, next: Kind) -> bool {
        let top = self.open.last();
        if self.is_after_arm() {
            return true;
        }
        let is_end = next.is_close()
            || matches!(
                next,
                Kind::Gt | Kind::Or | Kind::OpenBrace | Kind::Semi | Kind::Eq
            );
        let is_fixed = top.is_some_and(|top| next.is_close() && top.is_group && top.commas == 0);
        is_end && !is_fixed
    }

    fn is_after_arm(&self) -> bool {
        let in_braces = self
            .open
            .last()
            .is_none_or(|top| top.kind == Kind::OpenBrace);
        in_braces && (self.previous == Kind::CloseBrace || self.last == b'}')
    }

    fn starts_body(&self) -> bool {
        matches!(self.previous, Kind::Or | Kind::OrOr | Kind::FatArrow)
    }

    /// Whether the text may have something here that the source does not.
    pub(super) fn added(&mut self, next: Kind) -> bool {
        if self.in_macro() {
            return false;
        }
        let top = self.open.last().copied();
        let byte = self.peek();
        let is_fine = match byte {
            b',' => self.may_change_comma(next),
            b'{' if self.starts_body() => {
                self.push(Kind::OpenBrace, Side::Added, b'}', 2);
                self.previous = Kind::OpenBrace;
                true
            }
            b'}' if top.is_some_and(|top| top.side == Side::Added) => {
                self.open.pop();
                let starts_arm = matches!(next, Kind::OpenParen | Kind::OpenBracket)
                    && self.previous == Kind::Comma;
                self.previous = Kind::CloseBrace;
                starts_arm || ends_body(next)
            }
            b';' => top.is_some_and(|top| {
                let leaves = matches!(top.statement, Kind::Return | Kind::Break | Kind::Continue);
                let ends = next == Kind::CloseBrace || top.side == Side::Added;
                top.kind == Kind::OpenBrace && leaves && ends
            }),
            b'"' if self.previous == Kind::Extern && next != Kind::Text => {
                return self.v.text[self.at..].starts_with(b"\"C\"")
                    && self.accept(3, b'"').is_some();
            }
            _ => false,
        };
        is_fine && self.accept(1, byte).is_some()
    }
}

/// Whether the body of a closure or an arm ends before this token.
fn ends_body(next: Kind) -> bool {
    next.is_close() || matches!(next, Kind::Comma | Kind::Semi | Kind::End) || next.is_word() || {
        matches!(
            next,
            Kind::Pound
                | Kind::And
                | Kind::AndAnd
                | Kind::Or
                | Kind::Minus
                | Kind::DotDot
                | Kind::PathSep
                | Kind::Lt
                | Kind::OuterDoc
        )
    }
}
