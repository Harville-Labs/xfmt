use std::ops::Range;

/// The spaces that HTML joins into one.
pub(super) fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\x0C' | b'\r')
}

pub(super) fn is_blank(text: &[u8]) -> bool {
    text.iter().copied().all(is_space)
}

/// How many bytes of space a text starts with.
pub(super) fn space_before(text: &[u8]) -> usize {
    text.iter().take_while(|&&byte| is_space(byte)).count()
}

/// How many bytes of space a text ends with.
pub(super) fn space_after(text: &[u8]) -> usize {
    text.iter()
        .rev()
        .take_while(|&&byte| is_space(byte))
        .count()
}

pub(super) fn newlines(text: &[u8]) -> usize {
    memchr::memchr_iter(b'\n', text).count()
}

/// How many line breaks a text starts with, before anything else.
pub(super) fn newlines_before(text: &[u8]) -> usize {
    newlines(&text[..space_before(text)])
}

pub(super) fn newlines_after(text: &[u8]) -> usize {
    newlines(&text[text.len() - space_after(text)..])
}

/// The part of `range` without the space around it.
pub(super) fn trimmed(source: &[u8], range: Range<usize>) -> Range<usize> {
    let start = range.start + space_before(&source[range.clone()]);
    let end = range.end - space_after(&source[start..range.end]);
    start..end
}

/// The part of `range` without the space before it.
pub(super) fn without_start(source: &[u8], range: Range<usize>) -> Range<usize> {
    range.start + space_before(&source[range.clone()])..range.end
}

/// The words in `range`, by their places in the file.
pub(super) fn words(source: &[u8], range: Range<usize>) -> impl Iterator<Item = Range<usize>> {
    let mut at = range.start;
    std::iter::from_fn(move || {
        at += space_before(&source[at..range.end]);
        let start = at;
        let rest = &source[start..range.end];
        at += rest.iter().take_while(|&&byte| !is_space(byte)).count();
        (start < at).then_some(start..at)
    })
}
