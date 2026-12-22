use unicode_width::UnicodeWidthChar;

pub fn display_width(text: &[u8]) -> usize {
    if text.is_ascii() {
        return text.len();
    }
    String::from_utf8_lossy(text)
        .chars()
        .map(|character| character.width().unwrap_or(0))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::display_width;

    #[test]
    fn wide_characters_take_two_columns_and_combining_marks_none() {
        assert_eq!(display_width(b"abc"), 3);
        assert_eq!(display_width("é漢e\u{301}".as_bytes()), 4);
    }
}
