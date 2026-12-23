use super::{
    arithmetic,
    token::{Kind, Token},
};
use crate::Unformattable;

const CHANGED: &str = "the result would not run the same commands, which is a bug in xfmt";

/// Checks that two scripts have the same commands, here-documents and comments, each in the same
/// order. Only line breaks, spaces and `;` can differ.
pub(super) fn same_tokens(
    (source, before): (&[u8], &[Token]),
    (out, after): (&[u8], &[Token]),
) -> Result<(), Unformattable> {
    let mut others = after.iter();
    for token in before {
        if matches!(token.kind, Kind::Comment | Kind::HeredocBody) {
            continue;
        }
        let other = others.find(|other| !matches!(other.kind, Kind::Comment | Kind::HeredocBody));
        if !other.is_some_and(|other| is_same((source, token), (out, other))) {
            return fail(token.start());
        }
    }
    if others.any(|other| !matches!(other.kind, Kind::Comment | Kind::HeredocBody)) {
        return fail(source.len());
    }
    for kind in [Kind::Comment, Kind::HeredocBody] {
        let mut others = after.iter().filter(|other| other.kind == kind);
        for token in before.iter().filter(|token| token.kind == kind) {
            let other = others.next();
            if other.is_none_or(|other| other.text(out) != token.text(source)) {
                return fail(token.start());
            }
        }
        if others.next().is_some() {
            return fail(source.len());
        }
    }
    Ok(())
}

fn is_same((source, token): (&[u8], &Token), (out, other): (&[u8], &Token)) -> bool {
    let (text, other_text) = (token.text(source), other.text(out));
    let is_restyled = match token.kind {
        Kind::BranchEnd => text.is_empty() && other_text == b";;",
        Kind::SubstitutionOpen => text == b"`" && other_text == b"$(",
        Kind::SubstitutionClose => text == b"`" && other_text == b")",
        Kind::Arithmetic | Kind::ArithmeticExpansion => arithmetic::is_same(text, other_text),
        _ => false,
    };
    token.kind == other.kind
        && token.starts_command() == other.starts_command()
        && token.is_glued() == other.is_glued()
        && (text == other_text || is_restyled)
}

pub(super) fn fail(offset: usize) -> Result<(), Unformattable> {
    Err(Unformattable {
        offset,
        reason: CHANGED,
    })
}
