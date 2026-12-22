#![allow(clippy::unwrap_used)]

use std::path::Path;

use xfmt_format::{Formatter, Unformattable};
use xfmt_syntax::{Scanner, for_path};

pub fn format(source: &str) -> Result<String, Unformattable> {
    let syntax = for_path(Path::new("a.py")).unwrap().1;
    let scanner = Scanner::new(syntax);
    let mut spans = Vec::new();
    scanner.scan(source.as_bytes(), |span| spans.push(span));
    let mut out = Vec::new();
    let mut formatter = Formatter::new(syntax).unwrap();
    formatter.format(source.as_bytes(), &spans, &mut out)?;
    Ok(String::from_utf8(out).unwrap())
}

/// Checks one result, and that formatting it again changes nothing.
#[allow(dead_code)]
#[track_caller]
pub fn formats(source: &str, expected: &str) {
    assert_eq!(format(source).unwrap(), expected, "formatting\n{source}");
    assert_eq!(format(expected).unwrap(), expected, "formatting it again");
}
