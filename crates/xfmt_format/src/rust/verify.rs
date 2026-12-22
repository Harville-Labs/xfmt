//! Checks that the formatted text holds the tokens and comments of the source, in order.

use super::{
    moved,
    token::{Comment, Kind, MULTILINE, SPACE, TIGHT, Token},
    words::is_word,
};
use crate::Unformattable;

/// A bracket that is open at some point, and how it differs between the source and the text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Both,
    /// Only the source has it.
    Dropped,
    /// Only the text has it.
    Added,
}

#[derive(Clone, Copy)]
pub(super) struct Open {
    pub(super) kind: Kind,
    pub(super) side: Side,
    /// What the text closes it with.
    pub(super) close: u8,
    pub(super) commas: u32,
    /// Parentheses that make a tuple if they hold a comma.
    pub(super) is_group: bool,
    /// A macro call is around it.
    pub(super) is_macro: bool,
    /// The first token of the statement being read.
    pub(super) statement: Kind,
    pub(super) starts: bool,
}

pub(super) struct Verifier<'a> {
    pub(super) source: &'a [u8],
    pub(super) tokens: &'a [Token],
    pub(super) comments: &'a [Comment],
    /// Runs of imports or modules that were sorted: the first token, the end and the count.
    pub(super) moved: &'a [(u32, u32, u32)],
    pub(super) text: &'a [u8],
}

pub(super) struct Walk<'v, 'a> {
    pub(super) v: &'v Verifier<'a>,
    /// Where the next token starts in the text.
    pub(super) at: usize,
    /// Whether nothing separates it from the token before it.
    pub(super) is_tight: bool,
    pub(super) comment: usize,
    pub(super) open: Vec<Open>,
    pub(super) previous: Kind,
    pub(super) before_previous: Kind,
    /// The last byte written before `at` that is not a space.
    pub(super) last: u8,
}

impl Verifier<'_> {
    pub(super) fn check(&self) -> Result<(), Unformattable> {
        if self.source == self.text {
            return Ok(());
        }
        let mut walk = Walk {
            v: self,
            at: 0,
            is_tight: false,
            comment: 0,
            open: Vec::new(),
            previous: Kind::Semi,
            before_previous: Kind::Semi,
            last: b';',
        };
        walk.run()
    }
}

impl Walk<'_, '_> {
    fn run(&mut self) -> Result<(), Unformattable> {
        let mut index = 0;
        let mut run = 0;
        self.skip_space().ok_or_else(|| self.changed(0))?;
        loop {
            if let Some(&(first, end, count)) = self.v.moved.get(run)
                && first as usize <= index
            {
                run += 1;
                if (first as usize) < index {
                    continue;
                }
                if self.in_macro() {
                    return Err(self.changed(index));
                }
                let (length, comments) = moved::check(self.v, (first, end, count), self.at)
                    .ok_or_else(|| self.changed(index))?;
                self.at += length;
                index = end as usize;
                self.comment = comments;
                self.previous = Kind::Semi;
                self.last = b';';
                self.skip_space().ok_or_else(|| self.changed(index))?;
                continue;
            }
            let token = self.v.tokens[index];
            if token.kind == Kind::End {
                break;
            }
            let until = self
                .v
                .moved
                .get(run)
                .map_or(usize::MAX, |run| run.0 as usize);
            index = self.same(index, until).ok_or_else(|| self.changed(index))?;
            let token = self.v.tokens[index];
            if index == until || token.kind == Kind::End {
                continue;
            }
            index += self.step(index, token).ok_or_else(|| self.changed(index))?;
        }
        if self.at != self.v.text.len()
            || self.comment != self.v.comments.len()
            || !self.open.is_empty()
        {
            return Err(self.changed(index));
        }
        Ok(())
    }

    fn changed(&self, index: usize) -> Unformattable {
        let index = index.min(self.v.tokens.len() - 1);
        Unformattable {
            offset: self.v.tokens[index].start as usize,
            reason: "formatting would change what the code means",
        }
    }

    pub(super) fn peek(&self) -> u8 {
        self.v.text.get(self.at).copied().unwrap_or(0)
    }

    /// Moves past spaces and comments, and checks each comment against the source.
    fn skip_space(&mut self) -> Option<()> {
        let text = self.v.text;
        let start = self.at;
        loop {
            while matches!(text.get(self.at), Some(b' ' | b'\n' | b'\t')) {
                self.at += 1;
            }
            let Some(&comment) = self.v.comments.get(self.comment) else {
                break;
            };
            let rest = &text[self.at..];
            let is_comment = rest.starts_with(b"//")
                || rest.starts_with(b"/*")
                || self.at == 0 && rest.starts_with(b"#!") && comment.start == 0;
            if !is_comment {
                break;
            }
            let Some(length) = same_lines(comment.text(self.v.source), rest) else {
                break;
            };
            let ends_line = matches!(rest.get(length), Some(b'\n') | None);
            if !comment.is_block && !ends_line {
                break;
            }
            self.at += length;
            self.comment += 1;
        }
        self.is_tight = self.at == start;
        Some(())
    }

    pub(super) fn accept(&mut self, length: usize, last: u8) -> Option<()> {
        self.at += length;
        self.last = last;
        self.skip_space()
    }

    /// Reads the tokens that are written in the text as they are in the source, spaces and
    /// comments included. Returns the first token after them.
    fn same(&mut self, index: usize, until: usize) -> Option<usize> {
        let mut index = index;
        let tokens = self.v.tokens;
        if self.comment != tokens[index].comments as usize {
            return Some(index);
        }
        let from = tokens[index].start as usize;
        let at = self.at;
        let end = from + common_length(&self.v.source[from..], &self.v.text[at..]);
        while index < until {
            let token = tokens[index];
            let next = tokens[index + 1];
            let is_nested = token.kind == next.kind && token.kind.is_open();
            let closes_change =
                token.kind.is_close() && self.open.last().is_none_or(|top| top.side != Side::Both);
            let known = if next.kind.is_doc() || next.kind == Kind::Slash {
                next.end
            } else {
                next.start + 1
            };
            if known as usize > end || is_nested || closes_change {
                break;
            }
            self.at = at + token.start as usize - from;
            self.track(token, index)?;
            self.advance(token.kind);
            self.at = at + next.start as usize - from;
            self.comment = next.comments as usize;
            self.is_tight = next.start == token.end;
            self.last = self.v.source[token.end as usize - 1];
            index += 1;
        }
        Some(index)
    }

    /// Matches a token with the text. Returns how many tokens were read.
    fn step(&mut self, index: usize, token: Token) -> Option<usize> {
        let old = token.text(self.v.source);
        let rest = &self.v.text[self.at..];
        let mut length = old.len();
        let is_same = if token.has(MULTILINE) || token.kind.is_doc() {
            let found = if token.kind.is_doc() {
                same_lines(old, rest)
            } else {
                rest.starts_with(old).then_some(old.len())
            };
            length = found.unwrap_or(0);
            found.is_some()
        } else {
            rest.starts_with(old)
        };
        let next = self.v.tokens[index + 1].kind;
        if is_same && !self.is_dropped_anyway(token.kind, index) {
            if self.is_tight && !token.has(TIGHT) && self.merges(token, old[0]) {
                return None;
            }
            self.track(token, index)?;
            self.advance(token.kind);
            self.accept(length, old[old.len() - 1])?;
            return Some(1);
        }
        if let Some(count) = self.dropped(token.kind, next, index) {
            return Some(count);
        }
        if self.added(token.kind) {
            return Some(0);
        }
        None
    }

    fn merges(&self, token: Token, next: u8) -> bool {
        let opens_type = next == b'<' && !token.has(SPACE);
        if opens_type && self.last == b'<' {
            return false;
        }
        let in_macro = self.in_macro();
        if token.kind == Kind::And && !token.has(SPACE) && self.last == b'&' && !in_macro {
            return false;
        }
        if is_word(self.last) {
            return is_word(next) || matches!(next, b'"' | b'\'' | b'#');
        }
        match next {
            b'=' => b"=!<>+-*/%^&|".contains(&self.last),
            b'>' => b"-=".contains(&self.last),
            b'<' | b'&' | b'|' | b':' | b'.' => self.last == next,
            b'/' | b'*' => self.last == b'/',
            _ => false,
        }
    }

    pub(super) fn advance(&mut self, kind: Kind) {
        self.before_previous = self.previous;
        self.previous = kind;
    }

    /// Keeps the open brackets up to date for a token that both sides have.
    fn track(&mut self, token: Token, index: usize) -> Option<()> {
        let kind = token.kind;
        if kind.is_open() {
            self.start_statement(kind);
            let close = match kind {
                Kind::OpenParen => b')',
                Kind::OpenBracket => b']',
                _ => b'}',
            };
            self.push(kind, Side::Both, close, index);
            return Some(());
        }
        if kind.is_close() {
            let top = self.open.pop()?;
            return (top.side == Side::Both && top.close == self.peek()).then_some(());
        }
        let top_is_dropped = self
            .open
            .last()
            .is_some_and(|top| top.side == Side::Dropped);
        if kind == Kind::Semi && top_is_dropped {
            return None;
        }
        self.start_statement(kind);
        if let Some(top) = self.open.last_mut() {
            top.commas += u32::from(kind == Kind::Comma);
        }
        Some(())
    }

    fn start_statement(&mut self, kind: Kind) {
        let ends = matches!(
            self.previous,
            Kind::OpenBrace | Kind::Semi | Kind::CloseBrace
        );
        let previous = self.previous;
        let follows_label = previous == Kind::Colon && self.before_previous == Kind::Lifetime;
        if let Some(top) = self.open.last_mut()
            && (ends || top.starts)
        {
            let goes_on = previous == Kind::CloseBrace
                && !top.starts
                && (!kind.is_word() || matches!(kind, Kind::Else | Kind::As));
            if !goes_on {
                top.statement = kind;
            }
            top.starts = false;
        } else if let Some(top) = self.open.last_mut()
            && follows_label
            && top.statement == Kind::Lifetime
        {
            top.statement = kind;
        }
    }

    pub(super) fn push(&mut self, kind: Kind, side: Side, close: u8, index: usize) {
        let is_macro = self.previous == Kind::Not && self.before_previous == Kind::Name && {
            let name = self.v.tokens[index - 2].text(self.v.source);
            name != b"vec"
        };
        let inherits = self.open.last().is_some_and(|top| top.is_macro);
        self.open.push(Open {
            kind,
            side,
            close,
            commas: 0,
            is_group: kind == Kind::OpenParen && self.starts_group(),
            is_macro: is_macro || inherits,
            statement: Kind::Semi,
            starts: true,
        });
    }

    /// Whether a parenthesis here holds an expression, a type or a pattern, and no arguments.
    pub(super) fn starts_group(&self) -> bool {
        let is_call = matches!(
            self.previous,
            Kind::Name
                | Kind::SelfType
                | Kind::SelfValue
                | Kind::Gt
                | Kind::CloseParen
                | Kind::CloseBracket
                | Kind::Question
                | Kind::Super
                | Kind::Fn
        );
        let is_macro = self.previous == Kind::Not && self.before_previous == Kind::Name;
        !is_call && !is_macro
    }
}

/// Returns how many bytes are the same at the start of both.
fn common_length(old: &[u8], new: &[u8]) -> usize {
    const CHUNK: usize = 16;
    let mut at = 0;
    while let (Some(old), Some(new)) = (
        old.get(at..).and_then(<[u8]>::first_chunk::<CHUNK>),
        new.get(at..).and_then(<[u8]>::first_chunk::<CHUNK>),
    ) {
        let differing = u128::from_le_bytes(*old) ^ u128::from_le_bytes(*new);
        if differing != 0 {
            return at + differing.trailing_zeros() as usize / 8;
        }
        at += CHUNK;
    }
    let rest = old[at..].iter().zip(&new[at..]);
    at + rest.take_while(|(old, new)| old == new).count()
}

/// Compares text line by line without the spaces around each line. Returns how much of `new`
/// matches all of `old`.
pub(super) fn same_lines(old: &[u8], new: &[u8]) -> Option<usize> {
    let mut at = 0;
    for (index, line) in old.split(|&byte| byte == b'\n').enumerate() {
        if index > 0 {
            if new.get(at) != Some(&b'\n') {
                return None;
            }
            at += 1;
            at += new[at..]
                .iter()
                .take_while(|&&byte| byte == b' ' || byte == b'\t')
                .count();
        }
        let line = if index > 0 {
            line.trim_ascii()
        } else {
            line.trim_ascii_end()
        };
        if !new[at..].starts_with(line) {
            return None;
        }
        at += line.len();
        at += new[at..].iter().take_while(|&&byte| byte == b' ').count();
    }
    Some(at)
}
