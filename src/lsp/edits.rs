use std::time::{Duration, Instant};

use lsp_types::TextEdit;
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

use super::document::{Document, Encoding};

const TIME_LIMIT: Duration = Duration::from_millis(200);

/// Returns small edits that turn the document into `new_text`. After the time limit the rest of
/// the text is covered by fewer and larger edits.
pub(crate) fn between(old: &Document, new_text: &str) -> Vec<TextEdit> {
    let deadline = Instant::now() + TIME_LIMIT;
    let new = Document::new(new_text.to_owned(), Encoding::Utf8);
    let lines = changes(old.text(), &old.lines(), new_text, &new.lines(), deadline);
    let mut edits = Vec::new();
    for line in lines {
        let (old_words, new_words) = (words(line.old), words(line.new));
        for word in changes(line.old, &old_words, line.new, &new_words, deadline) {
            let start = line.start + word.start;
            edits.push(TextEdit {
                range: old.range(start..start + word.old.len()),
                new_text: word.new.to_owned(),
            });
        }
    }
    edits
}

/// A stretch of the old text, where it starts, and what takes its place.
struct Change<'a> {
    start: usize,
    old: &'a str,
    new: &'a str,
}

/// Compares two texts that were cut into pieces.
fn changes<'a>(
    old: &'a str,
    old_pieces: &[&str],
    new: &'a str,
    new_pieces: &[&str],
    deadline: Instant,
) -> Vec<Change<'a>> {
    let ops =
        capture_diff_slices_deadline(Algorithm::Myers, old_pieces, new_pieces, Some(deadline));
    let (mut old_at, mut new_at) = (0, 0);
    let mut changes = Vec::new();
    for op in ops {
        let old_end = old_at + length(&old_pieces[op.old_range()]);
        let new_end = new_at + length(&new_pieces[op.new_range()]);
        if !matches!(op, DiffOp::Equal { .. }) {
            changes.push(Change {
                start: old_at,
                old: &old[old_at..old_end],
                new: &new[new_at..new_end],
            });
        }
        (old_at, new_at) = (old_end, new_end);
    }
    changes
}

fn length(pieces: &[&str]) -> usize {
    pieces.iter().map(|piece| piece.len()).sum()
}

/// Cuts a text into words, runs of blanks, line breaks and single characters. The two halves of a
/// line break stay together, since no position lies between them.
fn words(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let end = match first {
            '\r' if rest.starts_with("\r\n") => 2,
            ' ' | '\t' => end_of(rest, |character| matches!(character, ' ' | '\t')),
            _ if is_in_word(first) => end_of(rest, is_in_word),
            _ => first.len_utf8(),
        };
        let (word, after) = rest.split_at(end);
        words.push(word);
        rest = after;
    }
    words
}

fn is_in_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn end_of(text: &str, belongs: impl Fn(char) -> bool) -> usize {
    text.find(|character| !belongs(character))
        .unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    use lsp_types::TextDocumentContentChangeEvent;

    use super::between;
    use crate::lsp::document::{Document, Encoding};

    fn apply(old: &str, new: &str) -> usize {
        let mut document = Document::new(old.to_owned(), Encoding::Utf16);
        let edits = between(&document, new);
        for edit in edits.iter().rev() {
            document.apply(TextDocumentContentChangeEvent {
                range: Some(edit.range),
                range_length: None,
                text: edit.new_text.clone(),
            });
        }
        assert_eq!(document.text(), new);
        edits.iter().map(|edit| edit.new_text.len()).sum()
    }

    #[test]
    fn only_what_changed_is_replaced() {
        let old = "a = 1\nb  =  '😀é'\nc = 3\n";
        assert_eq!(apply(old, "a = 1\nb = '😀é'\nc = 3\n"), 2);
        assert_eq!(apply(old, old), 0);
    }

    #[test]
    fn edits_lead_to_the_new_text_across_line_breaks() {
        for (old, new) in [
            ("a\r\nb\r\n", "a\nb\n"),
            ("a\rb", "a\nb"),
            ("", "a\n"),
            ("a\n\n\n", ""),
            ("f(a,\nb)", "f(a, b)\n"),
        ] {
            apply(old, new);
        }
    }
}
