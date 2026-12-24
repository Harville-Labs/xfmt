use super::{
    lex::refuse,
    token::{Piece, PieceKind},
};
use crate::Unformattable;

pub(super) struct Gap {
    pub end: usize,
    pub has_newline: bool,
}

pub(super) fn line_end(bytes: &[u8], at: usize) -> usize {
    memchr::memchr(b'\n', &bytes[at..]).map_or(bytes.len(), |length| at + length)
}

const BYTE_ORDER_MARK: &[u8] = "\u{feff}".as_bytes();

/// Finds the end of the blanks and comments that start at `at`.
pub(super) fn skip(source: &str, at: usize) -> Result<Gap, Unformattable> {
    let bytes = source.as_bytes();
    let mut end = at;
    let mut has_newline = false;
    while let Some(piece) = piece(bytes, end)? {
        end = piece.end as usize;
        has_newline |= match piece.kind {
            PieceKind::Newlines => true,
            PieceKind::Block | PieceKind::DocBlock => {
                memchr::memchr(b'\n', &bytes[piece.start as usize..end]).is_some()
            }
            _ => false,
        };
    }
    Ok(Gap { end, has_newline })
}

/// Appends the blanks and comments of a gap that `skip` has read.
pub(super) fn pieces(source: &str, gap: std::ops::Range<usize>, out: &mut Vec<Piece>) {
    let mut at = gap.start;
    while at < gap.end {
        let Ok(Some(piece)) = piece(source.as_bytes(), at) else {
            return;
        };
        at = piece.end as usize;
        out.push(piece);
    }
}

fn piece(bytes: &[u8], at: usize) -> Result<Option<Piece>, Unformattable> {
    let run = |byte: u8| {
        at + bytes[at..]
            .iter()
            .take_while(|other| **other == byte)
            .count()
    };
    let (kind, end) = match bytes.get(at) {
        Some(b'\n') => (PieceKind::Newlines, run(b'\n')),
        Some(b' ') => (PieceKind::Spaces, run(b' ')),
        Some(b'\t') => (PieceKind::Tabs, run(b'\t')),
        Some(0x0b | 0x0c) => (PieceKind::Other, at + 1),
        Some(b'/') if bytes.get(at + 1) == Some(&b'/') => {
            let kind = if bytes.get(at + 2) == Some(&b'/') {
                PieceKind::DocLine
            } else {
                PieceKind::Line
            };
            (kind, line_end(bytes, at))
        }
        Some(b'/') if bytes.get(at + 1) == Some(&b'*') => {
            let is_doc = bytes.get(at + 2) == Some(&b'*') && bytes.get(at + 3) != Some(&b'/');
            let kind = if is_doc {
                PieceKind::DocBlock
            } else {
                PieceKind::Block
            };
            (kind, block_end(bytes, at)?)
        }
        Some(0xef) if at == 0 && bytes.starts_with(BYTE_ORDER_MARK) => {
            (PieceKind::ByteOrderMark, BYTE_ORDER_MARK.len())
        }
        _ => return Ok(None),
    };
    Ok(Some(Piece {
        kind,
        start: at as u32,
        end: end as u32,
    }))
}

fn block_end(bytes: &[u8], start: usize) -> Result<usize, Unformattable> {
    let mut depth = 1_usize;
    let mut at = start + 2;
    while let Some(offset) = memchr::memchr2(b'*', b'/', &bytes[at..]) {
        at += offset;
        match (bytes[at], bytes.get(at + 1)) {
            (b'*', Some(b'/')) => {
                depth -= 1;
                at += 2;
                if depth == 0 {
                    return Ok(at);
                }
            }
            (b'/', Some(b'*')) => {
                depth += 1;
                at += 2;
            }
            _ => at += 1,
        }
    }
    refuse(start, "a comment is never closed")
}
