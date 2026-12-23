use std::fs;

use xfmt_lint::Spot;

use crate::Known;

/// Reads files again to tell what a summary only has a hash of. It keeps one file at a time, and
/// is quick if places come in order.
pub(crate) struct Sources<'a> {
    files: &'a [Known],
    file: Option<usize>,
    text: String,
    /// The number of the last line that was asked for, from 1, and where it starts.
    line: (u32, usize),
}

impl<'a> Sources<'a> {
    pub(crate) fn new(files: &'a [Known]) -> Self {
        Self {
            files,
            file: None,
            text: String::new(),
            line: (1, 0),
        }
    }

    pub(crate) fn text(&mut self, file: usize) -> &str {
        if self.file != Some(file) {
            let bytes = fs::read(&self.files[file].path).unwrap_or_default();
            self.text = String::from_utf8_lossy(&bytes).into_owned();
            self.file = Some(file);
            self.line = (1, 0);
        }
        &self.text
    }

    /// The name that starts at a place.
    pub(crate) fn name(&mut self, file: usize, spot: Spot) -> String {
        self.text(file);
        if spot.line < self.line.0 {
            self.line = (1, 0);
        }
        while self.line.0 < spot.line {
            let Some(newline) = self.text[self.line.1..].find('\n') else {
                return String::new();
            };
            self.line = (self.line.0 + 1, self.line.1 + newline + 1);
        }
        let column = usize::try_from(spot.column).unwrap_or(usize::MAX);
        self.text[self.line.1..]
            .chars()
            .take_while(|&letter| letter != '\n')
            .skip(column.saturating_sub(1))
            .take_while(|&letter| letter.is_alphanumeric() || matches!(letter, '_' | '$'))
            .collect()
    }
}
