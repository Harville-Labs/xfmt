use std::ops::Range;

use super::{
    token::{Piece, PieceKind, Token},
    tree::{NONE, Node, Tree},
    trivia,
};

/// The blanks and comments around each token. The part up to the end of the line belongs to the
/// token before it.
#[derive(Default)]
pub(super) struct Gaps {
    pieces: Vec<Piece>,
    leading: Vec<Range<u32>>,
    trailing: Vec<Range<u32>>,
}

fn is_line(piece: &Piece) -> bool {
    piece.kind == PieceKind::Line
}

impl Gaps {
    pub fn read(&mut self, source: &str, tokens: &[Token]) {
        self.pieces.clear();
        self.leading.clear();
        self.trailing.clear();
        let mut end = 0;
        for (index, token) in tokens.iter().enumerate() {
            let start = self.pieces.len();
            if end < token.start {
                trivia::pieces(source, end as usize..token.start as usize, &mut self.pieces);
            }
            end = token.end;
            let mut middle = start;
            if index > 0 {
                middle += self.pieces[start..]
                    .iter()
                    .position(|piece| piece.kind == PieceKind::Newlines)
                    .unwrap_or(self.pieces.len() - start);
                self.trailing.push(start as u32..middle as u32);
            }
            self.leading.push(middle as u32..self.pieces.len() as u32);
        }
        let end = self.pieces.len() as u32;
        self.trailing.push(end..end);
    }

    fn slice(&self, ranges: &[Range<u32>], token: u32) -> &[Piece] {
        ranges.get(token as usize).map_or(&[], |range| {
            &self.pieces[range.start as usize..range.end as usize]
        })
    }

    pub fn leading(&self, token: u32) -> &[Piece] {
        self.slice(&self.leading, token)
    }

    pub fn trailing(&self, token: u32) -> &[Piece] {
        self.slice(&self.trailing, token)
    }

    /// What comes after a token on its line, from the first comment on.
    pub fn trailing_comments(&self, token: u32) -> &[Piece] {
        let trailing = self.trailing(token);
        let start = trailing
            .iter()
            .position(|piece| !piece.is_blank())
            .unwrap_or(trailing.len());
        &trailing[start..]
    }

    /// Everything between a token and the one before it.
    pub fn before(&self, token: u32) -> impl Iterator<Item = &Piece> {
        let previous = match token.checked_sub(1) {
            Some(previous) if token != NONE => self.trailing(previous),
            _ => &[],
        };
        previous.iter().chain(self.leading(token))
    }

    pub fn has_comment(&self, token: u32) -> bool {
        self.before(token).any(|piece| piece.is_comment())
    }

    pub fn has_line_comment(&self, token: u32) -> bool {
        self.before(token).any(is_line)
    }

    pub fn is_ignored(&self, source: &str, token: u32, marker: &str) -> bool {
        self.before(token).any(|piece| {
            let text = piece.text(source);
            let text = match piece.kind {
                PieceKind::Line => text.strip_prefix("//"),
                PieceKind::Block => text
                    .strip_prefix("/*")
                    .and_then(|text| text.strip_suffix("*/")),
                _ => None,
            };
            text.is_some_and(|text| text.trim() == marker)
        })
    }

    fn append(&mut self, parts: &[Piece]) -> Range<u32> {
        let start = self.pieces.len() as u32;
        self.pieces.extend_from_slice(parts);
        start..self.pieces.len() as u32
    }

    /// Moves a comment between an operator and its right side in front of the operator.
    pub fn move_comments(&mut self, tree: &Tree, source: &str) {
        for id in 0..tree.count() as u32 {
            if !tree.is(id, Node::Infix) {
                continue;
            }
            let children = tree.children(id);
            let [_, operator, right] = children else {
                continue;
            };
            let first =
                |child: &super::tree::Child| child.as_node().map_or(NONE, |id| tree.first(id));
            let right = first(right);
            let operator_start = first(operator);
            if right == NONE || operator_start == NONE || !self.has_comment(right) {
                continue;
            }
            if self.is_ignored_around(tree, source, id) {
                continue;
            }
            let operator_end = right - 1;
            let leading = self.leading(operator_start).to_vec();
            let mut trailing = self.trailing(operator_end).to_vec();
            let mut right_leading = self.leading(right).to_vec();
            let line_comment = if trailing.iter().any(is_line) {
                trailing.pop()
            } else {
                None
            };
            let is_mixed = [&trailing, &right_leading]
                .iter()
                .all(|pieces| pieces.iter().any(|piece| piece.is_comment()));
            if is_mixed {
                right_leading.splice(0..0, trailing.drain(..));
            }
            if leading
                .iter()
                .any(|piece| piece.kind == PieceKind::Newlines)
            {
                let mut joined = leading;
                joined.extend(line_comment);
                joined.extend(right_leading);
                self.leading[operator_start as usize] = self.append(&joined);
            } else {
                let left_end = operator_start - 1;
                let mut joined = self.trailing(left_end).to_vec();
                joined.extend(line_comment);
                self.trailing[left_end as usize] = self.append(&joined);
                self.leading[operator_start as usize] = self.append(&right_leading);
            }
            self.trailing[operator_end as usize] = self.append(&trailing);
            self.leading[right as usize] = 0..0;
        }
    }

    fn is_ignored_around(&self, tree: &Tree, source: &str, id: u32) -> bool {
        let mut at = Some(id);
        while let Some(node) = at {
            if matches!(tree.kind(node), Node::CodeBlockItem | Node::MemberItem)
                && self.is_ignored(source, tree.first(node), IGNORE)
            {
                return true;
            }
            at = tree.parent(node);
        }
        false
    }
}

pub(super) const IGNORE: &str = "swift-format-ignore";
pub(super) const IGNORE_FILE: &str = "swift-format-ignore-file";
