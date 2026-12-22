use std::ops::Range;

use lsp_types::{Position, Range as Span, TextDocumentContentChangeEvent};
use memchr::memchr2_iter;

/// The unit that a client counts columns in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Encoding {
    Utf8,
    #[default]
    Utf16,
}

impl Encoding {
    fn width(self, text: &str) -> usize {
        match self {
            Self::Utf8 => text.len(),
            Self::Utf16 => text.chars().map(char::len_utf16).sum(),
        }
    }
}

/// A text and where its lines start, with positions counted the way the client counts them.
#[derive(Debug, Clone)]
pub(crate) struct Document {
    text: String,
    starts: Vec<usize>,
    encoding: Encoding,
}

impl Document {
    pub(crate) fn new(text: String, encoding: Encoding) -> Self {
        let starts = line_starts(&text);
        Self {
            text,
            starts,
            encoding,
        }
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Returns the lines, each with its line break.
    pub(crate) fn lines(&self) -> Vec<&str> {
        self.starts
            .iter()
            .enumerate()
            .map(|(line, &start)| &self.text[start..self.end_of(line)])
            .filter(|line| !line.is_empty())
            .collect()
    }

    pub(crate) fn apply(&mut self, change: TextDocumentContentChangeEvent) {
        match change.range {
            Some(range) => {
                let start = self.offset(range.start);
                let end = self.offset(range.end).max(start);
                self.text.replace_range(start..end, &change.text);
            }
            None => self.text = change.text,
        }
        self.starts = line_starts(&self.text);
    }

    pub(crate) fn range(&self, range: Range<usize>) -> Span {
        Span::new(self.position(range.start), self.position(range.end))
    }

    /// Returns the end of the word at an offset, or of the line if no word starts there.
    pub(crate) fn end_of_token(&self, offset: usize) -> usize {
        let offset = self.text.ceil_char_boundary(offset);
        let line = self.starts.partition_point(|&start| start <= offset);
        let rest = without_break(&self.text[offset..self.end_of(line.saturating_sub(1))]);
        let word = rest
            .find(|character: char| !(character.is_alphanumeric() || character == '_'))
            .unwrap_or(rest.len());
        let length = if word == 0 {
            rest.trim_end().len()
        } else {
            word
        };
        offset + length
    }

    fn position(&self, offset: usize) -> Position {
        let offset = self.text.ceil_char_boundary(offset);
        let line = self.starts.partition_point(|&start| start <= offset) - 1;
        let column = self.encoding.width(&self.text[self.starts[line]..offset]);
        Position::new(saturate(line), saturate(column))
    }

    /// Returns the offset of a position. One past the end of its line or of the text is moved
    /// back, as the protocol asks.
    fn offset(&self, position: Position) -> usize {
        let line = position.line as usize;
        let Some(&start) = self.starts.get(line) else {
            return self.text.len();
        };
        let content = without_break(&self.text[start..self.end_of(line)]);
        let wanted = position.character as usize;
        let mut column = 0;
        for (at, character) in content.char_indices() {
            column += self.encoding.width(&content[at..at + character.len_utf8()]);
            if column > wanted {
                return start + at;
            }
        }
        start + content.len()
    }

    fn end_of(&self, line: usize) -> usize {
        self.starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.text.len())
    }
}

fn line_starts(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let breaks = memchr2_iter(b'\n', b'\r', bytes)
        .filter(|&at| bytes[at] == b'\n' || bytes.get(at + 1) != Some(&b'\n'));
    std::iter::once(0).chain(breaks.map(|at| at + 1)).collect()
}

fn without_break(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

fn saturate(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use lsp_types::{Position, Range, TextDocumentContentChangeEvent};

    use super::{Document, Encoding};

    fn changed(text: &str, encoding: Encoding, range: [u32; 4], new_text: &str) -> String {
        let mut document = Document::new(text.to_owned(), encoding);
        let [line, column, end_line, end_column] = range;
        document.apply(TextDocumentContentChangeEvent {
            range: Some(Range::new(
                Position::new(line, column),
                Position::new(end_line, end_column),
            )),
            range_length: None,
            text: new_text.to_owned(),
        });
        document.text
    }

    #[test]
    fn columns_count_the_units_of_the_encoding() {
        let text = "a = '😀é'  \n";
        assert_eq!(
            changed(text, Encoding::Utf16, [0, 7, 0, 8], "x"),
            "a = '😀x'  \n"
        );
        assert_eq!(
            changed(text, Encoding::Utf8, [0, 9, 0, 11], "x"),
            "a = '😀x'  \n"
        );
    }

    #[test]
    fn positions_outside_the_text_are_moved_into_it() {
        assert_eq!(
            changed("a\r\nb", Encoding::Utf16, [0, 9, 0, 9], "x"),
            "ax\r\nb"
        );
        assert_eq!(changed("a\nb", Encoding::Utf16, [7, 0, 9, 0], "x"), "a\nbx");
        assert_eq!(changed("😀", Encoding::Utf16, [0, 1, 0, 1], "x"), "x😀");
        assert_eq!(changed("abc", Encoding::Utf16, [0, 2, 0, 1], "x"), "abxc");
    }

    #[test]
    fn an_offset_inside_a_character_counts_as_the_end_of_it() {
        let document = Document::new("é = 1".to_owned(), Encoding::Utf16);
        assert_eq!(document.position(1), Position::new(0, 1));
        assert_eq!(document.end_of_token(1), "é = 1".len());
    }

    #[test]
    fn every_offset_has_a_position_that_leads_back_to_it() {
        let text = "a\r\né😀\r\rb\n\nc";
        for encoding in [Encoding::Utf8, Encoding::Utf16] {
            let document = Document::new(text.to_owned(), encoding);
            for (offset, _) in text.char_indices().filter(|&(at, _)| at != 2) {
                assert_eq!(document.offset(document.position(offset)), offset);
            }
        }
        assert_eq!(
            Document::new(text.to_owned(), Encoding::Utf8).lines().len(),
            6
        );
    }
}
