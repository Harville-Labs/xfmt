use super::{
    File, ItemKind,
    layout::ends_line,
    pieces::{Piece, is_in_parens, is_type_of_variable, only_template, without_line_breaks},
    token::Kind,
};
use crate::Unformattable;

const CHANGED: &str =
    "the result would not have the same values and comments, which is a bug in xfmt";

/// Checks that two files say the same, apart from the spellings that Terraform replaced.
pub(super) fn same_meaning(
    (source, before): (&[u8], &File),
    (out, after): (&[u8], &File),
) -> Result<(), Unformattable> {
    let is_same = before.items.len() == after.items.len()
        && plain(source, before) == plain(out, after);
    if is_same {
        Ok(())
    } else {
        Err(changed())
    }
}

pub(super) fn changed() -> Unformattable {
    Unformattable {
        offset: 0,
        reason: CHANGED,
    }
}

/// Lists the tokens of a file in one spelling, without the blank lines around it.
fn plain<'a>(source: &'a [u8], file: &File) -> Vec<(Kind, &'a [u8])> {
    let pieces: Vec<Piece> = file
        .tokens
        .iter()
        .map(|token| Piece {
            kind: token.kind,
            text: token.text(source),
            spaces: 0,
        })
        .collect();
    let mut words = Vec::with_capacity(pieces.len());
    let mut at = 0;
    for item in &file.items {
        match item.kind {
            ItemKind::Attribute => {
                words.extend(pieces[at..item.open].iter().map(word));
                let mut value = &pieces[item.open..item.end];
                if is_type_of_variable(file, source, item) {
                    words.extend(plain_type(value).into_iter().map(|text| (Kind::Text, text)));
                } else {
                    while let Some(inside) = inside(value) {
                        value = without_line_breaks(inside);
                    }
                    words.extend(value.iter().map(word));
                }
                at = item.end;
            }
            ItemKind::Block => {
                words.extend(pieces[at..=item.name].iter().map(word));
                let labels = pieces[item.name + 1..item.open]
                    .iter()
                    .filter(|piece| !matches!(piece.kind, Kind::OpenQuote | Kind::CloseQuote));
                words.extend(labels.map(|label| match label.kind {
                    Kind::Name => (Kind::Text, label.text),
                    _ => word(label),
                }));
                at = item.open;
            }
        }
    }
    words.extend(pieces[at..].iter().map(word));
    without_outer_blanks(words)
}

fn inside<'a, 'b>(value: &'b [Piece<'a>]) -> Option<&'b [Piece<'a>]> {
    only_template(value).or_else(|| is_in_parens(value).then(|| &value[1..value.len() - 1]))
}

fn plain_type<'a>(value: &[Piece<'a>]) -> Vec<&'a [u8]> {
    let texts: Vec<&[u8]> = value.iter().map(|piece| piece.text).collect();
    match texts[..] {
        [b"\"", b"string", b"\""] => vec![b"string"],
        [b"\"", b"list", b"\""] => vec![b"list", b"(", b"string", b")"],
        [b"\"", b"map", b"\""] => vec![b"map", b"(", b"string", b")"],
        [word @ (b"list" | b"map" | b"set")] => vec![word, b"(", b"any", b")"],
        _ => texts,
    }
}

fn word<'a>(piece: &Piece<'a>) -> (Kind, &'a [u8]) {
    let text = match piece.kind {
        Kind::Comment if ends_line(piece) || !piece.text.starts_with(b"/*") => {
            piece.text.trim_ascii_end()
        }
        _ => piece.text,
    };
    (piece.kind, text)
}

fn without_outer_blanks<'a>(mut words: Vec<(Kind, &'a [u8])>) -> Vec<(Kind, &'a [u8])> {
    let is_blank = |word: &(Kind, &[u8])| word.0 == Kind::Newline;
    while words.last().is_some_and(is_blank) {
        words.pop();
    }
    let blanks = words.iter().take_while(|word| is_blank(word)).count();
    words.drain(..blanks);
    words
}
