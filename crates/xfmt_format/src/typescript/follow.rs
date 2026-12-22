use memchr::{memchr, memmem};

use super::{
    lexer::is_word,
    pieces::{Kind, Piece},
    token::Word,
    verify::is_same_comment,
};

/// Walks through the source and the output side by side.
struct Walk<'a> {
    source: &'a [u8],
    out: &'a [u8],
    /// Where the last piece ends in the source and in the output.
    read: usize,
    written: usize,
    last: Option<Piece>,
}

/// Whether the output has the same pieces as the source, in the same order, with no change that
/// could make a parser or a second layout read it differently. `false` only means that a closer
/// look is necessary.
///
/// Reading is a function of the tokens and of the few line breaks that end statements, so
/// output that passes parses into the same tree.
pub(crate) fn follows(source: &[u8], pieces: &[Piece], out: &[u8]) -> bool {
    let Some(first) = pieces.first() else {
        return false;
    };
    let mut walk = Walk {
        source,
        out,
        read: first.start as usize,
        written: space_length(out),
        last: None,
    };
    let mut index = 0;
    while index < pieces.len() {
        let skipped = walk.skip_same(&pieces[index..]);
        index += skipped;
        let Some(&piece) = pieces.get(index) else {
            break;
        };
        if skipped == 0 {
            if !walk.step(piece, pieces.get(index + 1)) {
                return false;
            }
            index += 1;
        }
    }
    walk.ends()
}

impl Walk<'_> {
    /// Passes the pieces in the stretch where both texts are equal, except for one that touches
    /// its end, and returns how many there were.
    fn skip_same(&mut self, pieces: &[Piece]) -> usize {
        let length = common_length(&self.source[self.read..], &self.out[self.written..]);
        let end = self.read + length;
        let count = pieces
            .iter()
            .position(|piece| piece.end as usize >= end)
            .unwrap_or(pieces.len());
        if let Some(last) = pieces[..count].last() {
            self.written += last.end as usize - self.read;
            self.read = last.end as usize;
        }
        let is_filled = |piece: &&Piece| piece.start < piece.end;
        self.last = pieces[..count]
            .iter()
            .rfind(is_filled)
            .copied()
            .or(self.last);
        count
    }

    fn step(&mut self, piece: Piece, next: Option<&Piece>) -> bool {
        let rest = &self.out[self.written..];
        let space = space_length(rest);
        let written = match piece.kind {
            Kind::Token
            | Kind::Opening
            | Kind::Heritage
            | Kind::Text
            | Kind::Block
            | Kind::Line => {
                let gap = &self.source[self.read..piece.start as usize];
                if !self.allows_gap(gap, &rest[..space], piece) {
                    return false;
                }
                self.length_of(piece, &rest[space..], next)
                    .map(|length| space + length)
            }
            Kind::Comma => Some(usize::from(rest.first() == Some(&b','))),
            Kind::Bar if rest.get(space) == Some(&b'|') => Some(space + 1),
            Kind::Bar => Some(0),
            Kind::Semicolon | Kind::Separator => match rest.first() {
                Some(b';') => Some(1),
                Some(b',') if piece.kind == Kind::Separator => Some(1),
                _ => matches!(rest.get(space), Some(b'}')).then_some(0),
            },
        };
        let Some(written) = written else {
            return false;
        };
        self.read = piece.end as usize;
        self.written += written;
        if piece.start < piece.end && !matches!(piece.kind, Kind::Comma | Kind::Bar) {
            self.last = Some(piece);
        }
        true
    }

    /// Whether the space before a piece can change like this.
    fn allows_gap(&self, before: &[u8], after: &[u8], piece: Piece) -> bool {
        let Some(last) = self.last else {
            return true;
        };
        if last.kind == Kind::Text {
            return before.is_empty() && after.is_empty();
        }
        let old = &self.source[last.start as usize..last.end as usize];
        let new = &self.source[piece.start as usize..piece.end as usize];
        let (Some(&end), Some(&start)) = (old.last(), new.first()) else {
            return false;
        };
        if after.is_empty() && !before.is_empty() && !stays_apart(old, start) {
            return false;
        }
        if memchr(b'\n', before).is_some() == memchr(b'\n', after).is_some() {
            return true;
        }
        let is_token = |kind| matches!(kind, Kind::Token | Kind::Heritage | Kind::Text);
        let ends_operand = is_word(end) || b")]}>\"'`".contains(&end);
        let word = |text: &[u8]| Word::of(text, text.len());
        let is_ending = || {
            matches!(new, b"=>" | b"++" | b"--" | b"!" | b"[" | b"<")
                || matches!(
                    word(new),
                    Word::Extends | Word::Is | Word::As | Word::Satisfies
                )
        };
        let can_move = piece.kind == Kind::Heritage;
        is_token(last.kind)
            && (can_move || is_token(piece.kind) || piece.kind == Kind::Opening)
            && old != b">"
            && !ends_statement(word(old))
            && (can_move || !(ends_operand && is_ending()))
    }

    /// How much of `out` a piece takes, if it is there.
    fn length_of(&self, piece: Piece, out: &[u8], next: Option<&Piece>) -> Option<usize> {
        let text = &self.source[piece.start as usize..piece.end as usize];
        match piece.kind {
            Kind::Line => {
                let text = text.trim_ascii_end();
                let ends = matches!(out.get(text.len()), None | Some(b'\n'));
                return (ends && out.starts_with(text)).then_some(text.len());
            }
            Kind::Block => {
                let length = memmem::find(out.get(2..)?, b"*/")? + 4;
                return is_same_comment(text, &out[..length]).then_some(length);
            }
            _ if out.starts_with(text) => return Some(text.len()),
            _ => {}
        }
        let &start = text.first()?;
        if piece.kind == Kind::Text {
            let &found = out.first()?;
            let length = 1 + space_length(&out[1..]);
            let is_blank = |text: &[u8]| {
                let space = &text[1..];
                space_length(space) == space.len() && memchr(b'\n', space).is_some()
            };
            let is_same = found == start && is_blank(text) && is_blank(&out[..length]);
            return is_same.then_some(length);
        }
        let is_quote = |byte: u8| matches!(byte, b'"' | b'\'');
        if is_quote(start) {
            let content = &text[1..text.len() - 1];
            let &quote = out.first()?;
            let is_plain = is_quote(quote) && memchr::memchr2(b'"', b'\'', content).is_none();
            let is_same = is_plain
                && out[1..].starts_with(content)
                && out.get(text.len() - 1) == Some(&quote);
            return is_same.then_some(text.len());
        }
        let is_arrow =
            next.is_some_and(|next| self.source[next.start as usize..].starts_with(b"=>"));
        let is_wrapped = is_arrow
            && is_word(start)
            && out.first() == Some(&b'(')
            && out[1..].starts_with(text)
            && out.get(1 + text.len()) == Some(&b')');
        is_wrapped.then_some(text.len() + 2)
    }

    /// Whether nothing else is left, and a comment at the end still ends its line.
    fn ends(&self) -> bool {
        let rest = &self.out[self.written..];
        let has_comment = self
            .last
            .is_some_and(|last| matches!(last.kind, Kind::Block | Kind::Line));
        let next = self.source[self.read..]
            .iter()
            .find(|byte| !matches!(byte, b' ' | b'\t'));
        space_length(rest) == rest.len() && (!has_comment || matches!(next, None | Some(b'\n')))
    }
}

/// Whether a token stays the same token when `start` comes right after it.
fn stays_apart(token: &[u8], start: u8) -> bool {
    let is_bracket = |byte| b"()[]{},;\"'`".contains(&byte);
    let end = token[token.len() - 1];
    is_bracket(end)
        || is_bracket(start)
        || is_word(end) != is_word(start)
            && !token[0].is_ascii_digit()
            && !matches!(end, b'.' | b'/')
}

/// Whether a line break after this word can change what it means.
fn ends_statement(word: Word) -> bool {
    !matches!(
        word,
        Word::Other
            | Word::Case
            | Word::Const
            | Word::Default
            | Word::Delete
            | Word::Do
            | Word::Else
            | Word::Extends
            | Word::Export
            | Word::Finally
            | Word::Implements
            | Word::Import
            | Word::In
            | Word::Instanceof
            | Word::New
            | Word::Try
            | Word::Typeof
            | Word::Var
            | Word::Void
    )
}

fn space_length(text: &[u8]) -> usize {
    text.iter()
        .take_while(|byte| matches!(byte, b' ' | b'\n' | b'\t'))
        .count()
}

/// How many bytes two texts have in common at their start.
fn common_length(left: &[u8], right: &[u8]) -> usize {
    let length = left.len().min(right.len());
    let (left, right) = (&left[..length], &right[..length]);
    let mut at = 0;
    while let (Some(old), Some(new)) = (left[at..].first_chunk(), right[at..].first_chunk()) {
        let changed = u64::from_le_bytes(*old) ^ u64::from_le_bytes(*new);
        if changed != 0 {
            return at + changed.trailing_zeros() as usize / 8;
        }
        at += old.len();
    }
    let rest = left[at..].iter().zip(&right[at..]);
    at + rest.take_while(|(old, new)| old == new).count()
}
