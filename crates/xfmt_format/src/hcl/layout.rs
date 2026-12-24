use xfmt_layout::write_spaces;

use super::{pieces::Piece, token::Kind};

/// A line of the file. It can hold line breaks inside a heredoc or a `/* */` comment.
#[derive(Debug, Clone, Copy)]
struct Line {
    start: usize,
    end: usize,
    /// Where the `=` is, if the whole value is on the line.
    equal: Option<usize>,
    /// Where the comment that ends the line is.
    comment: Option<usize>,
}

/// Works out the spaces before each piece.
pub(super) fn arrange(pieces: &mut [Piece], indent: usize) {
    let lines = lines(pieces);
    space(pieces, &lines);
    indent_lines(pieces, &lines, indent);
    align(pieces, &lines, |line| line.equal);
    align(pieces, &lines, |line| line.comment);
}

pub(super) fn write(pieces: &[Piece], out: &mut Vec<u8>, trims_comments: bool) {
    for piece in pieces {
        write_spaces(out, piece.spaces);
        if piece.kind == Kind::Comment && trims_comments {
            write_comment(piece.text, out);
        } else {
            out.extend_from_slice(piece.text);
        }
    }
}

fn write_comment(text: &[u8], out: &mut Vec<u8>) {
    let Some(line) = text.strip_suffix(b"\n") else {
        let is_block = text.starts_with(b"/*");
        out.extend_from_slice(if is_block {
            text
        } else {
            text.trim_ascii_end()
        });
        return;
    };
    out.extend_from_slice(line.trim_ascii_end());
    out.push(b'\n');
}

pub(super) fn ends_line(piece: &Piece) -> bool {
    piece.kind == Kind::Newline || (piece.kind == Kind::Comment && piece.text.ends_with(b"\n"))
}

fn lines(pieces: &[Piece]) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut start = 0;
    while start < pieces.len() {
        let length = pieces[start..].iter().position(ends_line);
        let end = length.map_or(pieces.len(), |length| start + length + 1);
        let has_comment = end - start > 1 && pieces[end - 1].kind == Kind::Comment;
        let comment = has_comment.then_some(end - 1);
        lines.push(Line {
            start,
            end,
            equal: equal(pieces, start, comment.unwrap_or(end)),
            comment,
        });
        start = end;
    }
    lines
}

fn equal(pieces: &[Piece], start: usize, end: usize) -> Option<usize> {
    let after_first = pieces.get(start + 1..end)?;
    let at = start
        + 1
        + after_first
            .iter()
            .position(|piece| piece.kind == Kind::Equal)?;
    let changes = pieces[at..end]
        .iter()
        .map(|piece| piece.kind.bracket_change());
    (changes.sum::<i32>() == 0).then_some(at)
}

fn indent_lines(pieces: &mut [Piece], lines: &[Line], indent: usize) {
    let mut levels: Vec<i32> = Vec::new();
    for line in lines {
        let first = &pieces[line.start];
        if first.kind == Kind::Newline {
            pieces[line.start].spaces = 0;
            continue;
        }
        let is_text = matches!(first.kind, Kind::Text | Kind::CloseHeredoc);
        let mut change = pieces[line.start..line.end]
            .iter()
            .take_while(|piece| piece.kind != Kind::OpenHeredoc)
            .map(|piece| piece.kind.bracket_change())
            .sum::<i32>();
        while change < 0
            && let Some(level) = levels.last_mut()
        {
            if *level > -change {
                *level += change;
                break;
            }
            change += *level;
            levels.pop();
        }
        pieces[line.start].spaces = if is_text { 0 } else { indent * levels.len() };
        if change > 0 {
            levels.push(change);
        }
    }
}

/// Puts what `cell` finds in the same column, for lines next to each other that have it.
fn align(pieces: &mut [Piece], lines: &[Line], cell: impl Fn(&Line) -> Option<usize>) {
    for chain in lines.chunk_by(|a, b| cell(a).is_some() == cell(b).is_some()) {
        let width = |line: &Line| {
            let end = cell(line).unwrap_or(line.start);
            columns(&pieces[line.start..end])
        };
        let widths: Vec<usize> = chain.iter().map(width).collect();
        let widest = widths.iter().copied().max().unwrap_or(0);
        for (line, width) in chain.iter().zip(widths) {
            if let Some(at) = cell(line) {
                pieces[at].spaces = widest - width + 1;
            }
        }
    }
}

fn columns(pieces: &[Piece]) -> usize {
    let width = |piece: &Piece| piece.spaces + characters(piece.text);
    pieces.iter().map(width).sum()
}

/// Counts the characters that a reader sees. An accent of its own belongs to the letter before it.
fn characters(text: &[u8]) -> usize {
    if text.is_ascii() {
        return text.len();
    }
    let is_mark =
        |character: &char| matches!(character, '\u{300}'..='\u{36f}' | '\u{200d}' | '\u{fe0f}');
    String::from_utf8_lossy(text)
        .chars()
        .filter(|character| !is_mark(character))
        .count()
}

fn space(pieces: &mut [Piece], lines: &[Line]) {
    for line in lines {
        for at in line.start + 1..line.end {
            let before = (at >= line.start + 2).then(|| pieces[at - 2].kind);
            pieces[at].spaces =
                usize::from(has_space_between(&pieces[at - 1], &pieces[at], before));
        }
    }
}

/// Whether a space comes between two pieces. `before` is what comes before both.
fn has_space_between(first: &Piece, second: &Piece, before: Option<Kind>) -> bool {
    let starts_index = first.kind == Kind::Name
        || first.kind == Kind::Number
        || first.kind.closes()
        || first.kind == Kind::CloseQuote;
    match (first.kind, second.kind) {
        (_, Kind::Newline) => false,
        (Kind::Name, Kind::OpenParen) => false,
        (Kind::Dot | Kind::Namespace, _) | (_, Kind::Dot | Kind::Namespace) => false,
        (_, Kind::Comma | Kind::Ellipsis) => false,
        (Kind::Comma, _) => true,
        (Kind::Text | Kind::OpenQuote | Kind::OpenHeredoc, _)
        | (_, Kind::Text | Kind::CloseQuote | Kind::CloseHeredoc) => false,
        (Kind::Name, _) if first.text == b"in" && before == Some(Kind::Name) => true,
        (_, Kind::OpenBracket) if starts_index => false,
        (Kind::Bang, _) => false,
        (Kind::Minus, _) => before.is_some_and(ends_value),
        (Kind::OpenBrace, Kind::CloseBrace) => false,
        (Kind::OpenBrace, _) | (_, Kind::CloseBrace) => true,
        (Kind::OpenTemplate | Kind::OpenDirective, Kind::OpenBrace) => true,
        (Kind::CloseTemplate, Kind::OpenTemplate | Kind::OpenDirective) => false,
        (first, _) if first.opens() => false,
        (_, second) if second.closes() => false,
        _ => true,
    }
}

/// Whether a `-` after this subtracts, rather than negates what follows it.
fn ends_value(kind: Kind) -> bool {
    !matches!(
        kind,
        Kind::OpenParen
            | Kind::OpenBrace
            | Kind::OpenBracket
            | Kind::Equal
            | Kind::Colon
            | Kind::Comma
            | Kind::Question
            | Kind::Arithmetic
            | Kind::Star
            | Kind::Minus
    )
}
