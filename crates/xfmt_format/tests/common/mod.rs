#![allow(clippy::unwrap_used)]

use std::path::Path;

use xfmt_format::{Formatter, Style, Unformattable};
use xfmt_syntax::{Scanner, for_path};

#[allow(dead_code)]
pub fn format(source: &str) -> Result<String, Unformattable> {
    format_file("a.py", source)
}

pub fn format_file(file: &str, source: &str) -> Result<String, Unformattable> {
    format_styled(file, source, Style::default())
}

#[allow(dead_code)]
pub fn format_styled(file: &str, source: &str, style: Style) -> Result<String, Unformattable> {
    let syntax = for_path(Path::new(file)).unwrap().1;
    let scanner = Scanner::new(syntax);
    let mut spans = Vec::new();
    scanner.scan(source.as_bytes(), |span| spans.push(span));
    let mut out = Vec::new();
    let mut formatter = Formatter::new(syntax).unwrap();
    formatter.style = style;
    formatter.format(source.as_bytes(), &spans, &mut out)?;
    Ok(String::from_utf8(out).unwrap())
}

/// Checks one result, and that formatting it again changes nothing.
#[allow(dead_code)]
#[track_caller]
pub fn formats(source: &str, expected: &str) {
    file_formats("a.py", source, expected);
}

#[allow(dead_code)]
#[track_caller]
pub fn file_formats(file: &str, source: &str, expected: &str) {
    let format = |source| format_file(file, source).unwrap();
    assert_eq!(format(source), expected, "formatting\n{source}");
    assert_eq!(format(expected), expected, "formatting it again");
}
