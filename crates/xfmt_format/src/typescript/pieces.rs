use super::token::Comment;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Token,
    /// A `{` whose layout follows the line break after it.
    Opening,
    /// The `extends` of a class or an interface, which can move to another line.
    Heritage,
    /// A bracket and the JSX text after it, up to the next `<` or `{`.
    Text,
    Block,
    Line,
    /// A comma before a closing bracket, or the place where one could be.
    Comma,
    /// The place where a line break or a `}` ends a statement.
    Semicolon,
    /// What ends the member of a type, or the place where a line break does.
    Separator,
    /// The `|` before the first type of a union, or the place where one could be.
    Bar,
}

/// A token, a comment, or an optional mark, which is empty when the source leaves it out.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Piece {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) kind: Kind,
}

/// What the parser has read, in source order.
#[derive(Debug, Default)]
pub(crate) struct Pieces {
    list: Vec<Piece>,
}

impl Pieces {
    pub(crate) fn clear(&mut self) {
        self.list.clear();
    }

    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }

    pub(crate) fn truncate(&mut self, length: usize) {
        self.list.truncate(length);
    }

    #[inline]
    pub(crate) fn push(&mut self, kind: Kind, start: u32, end: u32) {
        self.list.push(Piece { start, end, kind });
    }

    pub(crate) fn comment(&mut self, comment: Comment) {
        let kind = if comment.is_block {
            Kind::Block
        } else {
            Kind::Line
        };
        self.push(kind, comment.start, comment.end);
    }

    /// Marks the place after the last token, or that token itself if it is the optional one.
    pub(crate) fn optional(&mut self, kind: Kind, source: &[u8], marks: &[u8]) {
        let place = self.after_last_token();
        if self.ends_with(source, marks) {
            self.change(place - 1, kind);
        } else {
            self.insert(place, kind);
        }
    }

    /// Where the comments after the last token start.
    pub(crate) fn after_last_token(&self) -> usize {
        let is_token = |piece: &Piece| !matches!(piece.kind, Kind::Block | Kind::Line);
        self.list
            .iter()
            .rposition(is_token)
            .map_or(0, |last| last + 1)
    }

    /// Whether the last token is one of these characters.
    pub(crate) fn ends_with(&self, source: &[u8], marks: &[u8]) -> bool {
        let last = self.after_last_token().checked_sub(1);
        last.map(|last| self.list[last]).is_some_and(|last| {
            last.kind == Kind::Token
                && last.end == last.start + 1
                && marks.contains(&source[last.start as usize])
        })
    }

    pub(crate) fn change(&mut self, index: usize, kind: Kind) {
        if let Some(piece) = self.list.get_mut(index) {
            piece.kind = kind;
        }
    }

    /// Adds an empty mark after the first `index` pieces.
    pub(crate) fn insert(&mut self, index: usize, kind: Kind) {
        let at = match index.checked_sub(1) {
            Some(last) => self.list[last].end,
            None => 0,
        };
        let mark = Piece {
            start: at,
            end: at,
            kind,
        };
        self.list.insert(index, mark);
    }

    /// The pieces between two places in the source, which must come after those of the last call.
    pub(crate) fn between(&self, cursor: &mut usize, start: u32, end: u32) -> &[Piece] {
        let rest = &self.list[*cursor..];
        let first = rest
            .iter()
            .position(|piece| piece.start >= start)
            .unwrap_or(rest.len());
        let length = rest[first..]
            .iter()
            .position(|piece| piece.end > end)
            .unwrap_or(rest.len() - first);
        *cursor += first + length;
        &rest[first..first + length]
    }
}
