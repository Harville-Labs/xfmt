use super::{
    directive::Directives,
    lex::{Lexer, problem},
    token::{Kind, Token},
};
use crate::Unformattable;

/// Checks that the written text reads as the same tokens and comments as the source.
pub(super) fn verify(
    (source, tokens): (&[u8], &[Token]),
    (text, written): (&[u8], &mut Vec<Token>),
    directives: &mut Directives,
    is_cpp: bool,
) -> Result<(), Unformattable> {
    written.clear();
    Lexer::new(text, is_cpp).run(written)?;
    let mut pairs = tokens.iter().zip(written.iter());
    let differs = pairs.position(|(old, new)| {
        old.kind != new.kind || !is_same((source, old), (text, new), directives, is_cpp)
    });
    match differs {
        None if tokens.len() == written.len() => Ok(()),
        differs => {
            let at = differs.unwrap_or(tokens.len() - 1);
            let reason = "formatting would change the code here";
            Err(problem(tokens[at].start as usize, reason))
        }
    }
}

fn is_same(
    (source, old): (&[u8], &Token),
    (text, new): (&[u8], &Token),
    directives: &mut Directives,
    is_cpp: bool,
) -> bool {
    let (before, after) = (old.text(source), new.text(text));
    if before == after {
        return touches((source, old), (text, new));
    }
    if old.kind == Kind::LineComment {
        return line_words(before) == line_words(after);
    }
    if old.kind == Kind::BlockComment {
        let lines = |text| <[u8]>::split(text, |&byte| byte == b'\n').map(<[u8]>::trim_ascii);
        return lines(before).eq(lines(after));
    }
    old.is_directive() && directives.is_same((source, *old), (text, *new), is_cpp)
}

/// Whether both of two `>` touch the one before, or neither does.
fn touches((source, old): (&[u8], &Token), (text, new): (&[u8], &Token)) -> bool {
    let is_joined = |text: &[u8], token: &Token| {
        let start = token.start as usize;
        start > 0 && text[start - 1] == b'>'
    };
    old.kind != Kind::Greater || is_joined(source, old) == is_joined(text, new)
}

/// Splits a line comment into its opening punctuation and its words.
fn line_words(comment: &[u8]) -> (&[u8], &[u8]) {
    let is_text = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b' ' | b'\t' | b'#');
    let start = comment.iter().position(is_text).unwrap_or(comment.len());
    let (opening, words) = comment.split_at(start);
    (opening, words.trim_ascii())
}
