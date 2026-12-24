use super::{CONTINUES, IS_DROPPED, Items, Stream};
use crate::swift::{
    item::{BreakKind, Comment, ELECTIVE, Indent, Item, MAY_CLOSE, Newlines, SOFT, Verbatim},
    token::{Kind, Piece, PieceKind},
    tree::{Id, NONE},
};
use xfmt_layout::display_width;

fn is_same_line_kind(kind: BreakKind) -> bool {
    matches!(
        kind,
        BreakKind::Same | BreakKind::Continue | BreakKind::Contextual
    )
}

impl Items {
    fn width(&self, source: &str, piece: Piece) -> usize {
        let text = piece.text(source);
        if matches!(piece.kind, PieceKind::Line | PieceKind::DocLine) {
            return display_width(text.as_bytes());
        }
        let mut lines = text.split('\n').peekable();
        let mut width = 1;
        while let Some(line) = lines.next() {
            let line = if lines.peek().is_some() {
                line.trim_end()
            } else {
                line
            };
            width += display_width(line.as_bytes());
        }
        width
    }

    fn add_comment(&mut self, source: &str, piece: Piece, indent: Option<Indent>) -> u32 {
        let part = self.comment_parts.len() as u32;
        self.comment_parts.push((piece.start, piece.end));
        let width = self.width(source, piece);
        self.comments.push(Comment {
            kind: piece.kind,
            indent,
            parts: part..part + 1,
            width,
        });
        self.comments.len() as u32 - 1
    }
}

impl Stream<'_> {
    pub(super) fn token(&mut self, token: u32) {
        let mut link = self.notes.before_ends[token as usize].0;
        while link != NONE {
            let next = self.notes.before[link as usize];
            let opens = match next.item {
                Item::Break { kind, .. } => {
                    matches!(kind, BreakKind::Open(_)) || is_same_line_kind(kind)
                }
                Item::Open { .. } => true,
                _ => false,
            };
            if !opens {
                break;
            }
            self.push(next.item);
            link = next.next;
        }
        self.leading_comments(token);
        while link != NONE {
            let next = self.notes.before[link as usize];
            self.push(next.item);
            link = next.next;
        }
        let place = self.tree.tokens[token as usize];
        if place.kind == Kind::MultilineString {
            self.multiline_string(token);
        } else if place.start < place.end && !self.has_flag(token, IS_DROPPED) {
            self.push(Item::Syntax {
                start: place.start,
                end: place.end,
            });
        }
        self.after_token(token);
    }

    fn multiline_string(&mut self, token: u32) {
        let place = self.tree.tokens[token as usize];
        let kind = if self.has_flag(token, CONTINUES) {
            BreakKind::Continue
        } else {
            BreakKind::Same
        };
        let hard = Newlines::Hard(1);
        let text = place.text(self.source);
        let mut lines = text.split('\n');
        let opening = lines.next().unwrap_or_default();
        let Some(closing) = lines.next_back() else {
            self.refusal.get_or_insert(token);
            return;
        };
        let indent = closing.len() - closing.trim_start_matches([' ', '\t']).len();
        let mut at = place.start;
        self.push(Item::Syntax {
            start: at,
            end: at + opening.trim_end().len() as u32,
        });
        at += opening.len() as u32 + 1;
        self.push(kind.with(0, hard));
        let mut has_lines = false;
        for line in lines {
            if !has_lines {
                has_lines = true;
            } else {
                self.push(kind.with(1, hard));
            }
            let is_blank = line.trim_start_matches([' ', '\t']).is_empty() && line.len() < indent;
            if !is_blank {
                if !line.starts_with(&closing[..indent]) {
                    self.refusal.get_or_insert(token);
                    return;
                }
                let start = at + indent as u32;
                let end = at + line.len() as u32;
                if start < end {
                    self.push(Item::Syntax { start, end });
                }
            }
            at += line.len() as u32 + 1;
        }
        if has_lines {
            self.push(kind.with(1, hard));
        }
        self.push(Item::Syntax {
            start: at + indent as u32,
            end: place.end,
        });
    }

    fn trailing_comment(&mut self, token: u32) -> Option<(bool, Piece)> {
        let piece = *self
            .gaps
            .trailing_comments(token)
            .iter()
            .chain(self.gaps.leading(token + 1))
            .next()?;
        match piece.kind {
            PieceKind::Line => Some((true, piece)),
            PieceKind::Block => Some((false, piece)),
            _ => None,
        }
    }

    fn push_trailing_comment(&mut self, token: u32, piece: Piece, ends_line: bool) {
        let is_alone = self.tree.token_kind(token) == Some(Kind::LeftParen)
            && self.tree.token_kind(token + 1) == Some(Kind::RightParen);
        if ends_line || !is_alone {
            self.push(Item::Space {
                size: if ends_line { 2 } else { 1 },
                is_flexible: true,
            });
        }
        let index = self.items.add_comment(self.source, piece, None);
        self.push(Item::Comment { index, ends_line });
        if !ends_line {
            self.push(BreakKind::Same.tight());
        }
    }

    /// Appends the comment after a token and what else goes there.
    pub(super) fn after_token(&mut self, token: u32) {
        let mut comment = self.trailing_comment(token);
        if let Some((false, piece)) = comment {
            self.push_trailing_comment(token, piece, false);
            comment = None;
        }
        let mut group = self.notes.last_group[token as usize];
        while group != NONE {
            let items = self.notes.groups[group as usize];
            for index in items.start..items.end {
                let item = self.notes.after[index as usize];
                let takes_comment = match item {
                    Item::Break { kind, .. } => kind != MAY_CLOSE,
                    Item::DisableBreaking { .. } | Item::EnableBreaking => true,
                    _ => false,
                };
                if takes_comment && let Some((_, piece)) = comment.take() {
                    self.push_trailing_comment(token, piece, true);
                }
                self.push(item);
            }
            group = items.previous;
        }
        if let Some((_, piece)) = comment {
            self.push_trailing_comment(token, piece, true);
        }
    }

    fn leading_comments(&mut self, token: u32) {
        let mut pieces = std::mem::take(&mut self.notes.pieces);
        pieces.clear();
        if let Some(previous) = token.checked_sub(1) {
            pieces.extend_from_slice(self.gaps.trailing_comments(previous));
        }
        pieces.extend_from_slice(self.gaps.leading(token));
        if self.tree.token_kind(token) == Some(Kind::Eof) {
            let end = pieces
                .iter()
                .rposition(|piece| piece.kind != PieceKind::Newlines)
                .map_or(0, |index| index + 1);
            pieces.truncate(end);
        }
        self.leading_pieces(token, &pieces);
        self.notes.pieces = pieces;
    }

    fn leading_pieces(&mut self, token: u32, pieces: &[Piece]) {
        let mut starts_file = token == 0;
        let mut needs_newline = false;
        let mut indent = None;
        for (index, piece) in pieces.iter().enumerate() {
            match piece.kind {
                PieceKind::Line | PieceKind::DocLine => {
                    if index > 0 || starts_file || piece.kind == PieceKind::DocLine {
                        self.push_comment(*piece, indent);
                        self.newlines(SOFT);
                        starts_file = false;
                    }
                    needs_newline = true;
                    indent = None;
                }
                PieceKind::DocBlock => {
                    self.push_comment(*piece, indent);
                    self.newlines(SOFT);
                    starts_file = false;
                    needs_newline = false;
                    indent = None;
                }
                PieceKind::Block => {
                    if index > 0 || starts_file {
                        self.push_comment(*piece, indent);
                        let is_spaced = pieces
                            .get(index + 1)
                            .is_some_and(|piece| piece.kind == PieceKind::Spaces);
                        self.push(BreakKind::Same.with(u8::from(is_spaced), ELECTIVE));
                        starts_file = false;
                    }
                    needs_newline = false;
                    indent = None;
                }
                PieceKind::Newlines => {
                    indent = Some(Indent::Spaces(0));
                    if starts_file {
                        continue;
                    }
                    let count = piece.count() as u32;
                    if needs_newline || count > 1 || self.may_break_before(token) {
                        self.newlines(Newlines::Soft {
                            count,
                            is_from_source: true,
                        });
                    }
                }
                PieceKind::Spaces if indent == Some(Indent::Spaces(0)) => {
                    indent = Some(Indent::Spaces(piece.count() as u32));
                }
                PieceKind::Tabs if indent == Some(Indent::Spaces(0)) => {
                    indent = Some(Indent::Tabs(piece.count() as u32));
                }
                PieceKind::Spaces | PieceKind::Tabs => {}
                PieceKind::ByteOrderMark => {}
                PieceKind::Other => indent = None,
            }
        }
    }

    fn push_comment(&mut self, piece: Piece, indent: Option<Indent>) {
        let index = self.items.add_comment(self.source, piece, indent);
        self.push(Item::Comment {
            index,
            ends_line: false,
        });
    }

    /// Whether a line break of the source may stay before a token.
    fn may_break_before(&self, token: u32) -> bool {
        fn decide(item: Item) -> Option<bool> {
            match item {
                Item::Break { newlines, .. } => Some(
                    newlines
                        != Newlines::Elective {
                            ignores_source: true,
                        },
                ),
                Item::Comment { .. }
                | Item::Space { .. }
                | Item::Syntax { .. }
                | Item::Verbatim { .. } => Some(false),
                _ => None,
            }
        }
        let mut found = None;
        let mut link = self.notes.before_ends[token as usize].0;
        while link != NONE {
            let next = self.notes.before[link as usize];
            found = decide(next.item).or(found);
            link = next.next;
        }
        found
            .or_else(|| self.items.list.iter().rev().find_map(|item| decide(*item)))
            .unwrap_or(true)
    }

    fn newlines(&mut self, newlines: Newlines) {
        let Some(Item::Break {
            kind,
            size,
            newlines: existing,
        }) = self.items.list.get(self.last_break).copied()
        else {
            self.push(BreakKind::Same.with(0, newlines));
            return;
        };
        if self.can_join_newlines {
            self.items.list[self.last_break] = kind.with(size, existing.join(newlines));
            return;
        }
        let kind = match kind {
            BreakKind::Continue | BreakKind::Contextual => kind,
            _ => BreakKind::Same,
        };
        self.push(kind.with(0, newlines));
    }

    pub(super) fn push(&mut self, item: Item) {
        match (self.items.list.last().copied(), item) {
            (
                Some(Item::Break {
                    kind,
                    newlines: Newlines::Soft { count: 1, .. },
                    ..
                }),
                Item::Comment { index, .. },
            ) if is_same_line_kind(kind) => {
                if self.join_comments(index) {
                    return;
                }
            }
            (
                Some(Item::Space {
                    size: first,
                    is_flexible: is_first,
                }),
                Item::Space { size, is_flexible },
            ) if is_first || is_flexible => {
                let last = self.items.list.len() - 1;
                self.items.list[last] = Item::Space {
                    size: first.max(size),
                    is_flexible: true,
                };
                return;
            }
            _ => {}
        }
        match item {
            Item::Break { .. } => {
                self.last_break = self.items.list.len();
                self.can_join_newlines = true;
            }
            Item::Open { .. }
            | Item::DisableBreaking { .. }
            | Item::EnableBreaking
            | Item::ContextStart => {}
            _ => self.can_join_newlines = false,
        }
        self.items.list.push(item);
    }

    /// Joins the newest comment with the one on the line before it.
    fn join_comments(&mut self, index: u32) -> bool {
        let list = &mut self.items.list;
        let Some(Item::Comment {
            index: before,
            ends_line: false,
        }) = list.len().checked_sub(2).map(|index| list[index])
        else {
            return false;
        };
        let added = self.items.comments[index as usize].clone();
        let first = &mut self.items.comments[before as usize];
        if first.kind != added.kind
            || !matches!(added.kind, PieceKind::Line | PieceKind::DocLine)
            || first.parts.end != added.parts.start
        {
            return false;
        }
        first.parts.end = added.parts.end;
        first.width += added.width + 1;
        list.pop();
        self.last_break = list
            .iter()
            .rposition(|item| matches!(item, Item::Break { .. }))
            .unwrap_or(usize::MAX);
        self.can_join_newlines = false;
        true
    }

    /// Appends a node as it is, because a comment turns the formatter off.
    pub(super) fn verbatim(&mut self, node: Id) {
        let (first, last) = (self.first(node), self.last(node));
        self.leading_comments(first);
        let start = self.tree.tokens[first as usize].start;
        let mut end = self.tree.tokens[last as usize].end;
        if let Some(piece) = self.gaps.trailing(last).last() {
            end = piece.end;
        }
        if let Some(piece) = self
            .gaps
            .leading(last + 1)
            .first()
            .filter(|piece| matches!(piece.kind, PieceKind::Line | PieceKind::Block))
        {
            end = piece.end;
        }
        self.push_verbatim(start, end);
        self.push(BreakKind::Same.tight());
    }

    fn push_verbatim(&mut self, start: u32, end: u32) {
        self.items.verbatims.push(Verbatim { start, end });
        let index = self.items.verbatims.len() as u32 - 1;
        self.push(Item::Verbatim { index });
    }

    /// Appends the arguments of a rare attribute as they are, if they fit on one line.
    pub(super) fn other_arguments(&mut self, node: Id) {
        let (first, last) = (self.first(node), self.last(node));
        if first == NONE {
            return;
        }
        let mut inside = first + 1..=last;
        if inside.any(|token| {
            self.tree.tokens[token as usize].starts_line || self.gaps.has_comment(token)
        }) {
            self.refusal.get_or_insert(first);
        }
        self.leading_comments(first);
        self.push(Item::Syntax {
            start: self.tree.tokens[first as usize].start,
            end: self.tree.tokens[last as usize].end,
        });
        self.after_token(last);
    }
}
