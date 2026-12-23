use std::{collections::HashMap, fs};

use xfmt_lint::Spot;

use crate::Known;

/// Reads files again to tell what a summary only has a hash of.
pub(crate) struct Sources<'a> {
    files: &'a [Known],
    texts: HashMap<usize, String>,
}

impl<'a> Sources<'a> {
    pub(crate) fn new(files: &'a [Known]) -> Self {
        Self {
            files,
            texts: HashMap::new(),
        }
    }

    pub(crate) fn text(&mut self, file: usize) -> &str {
        self.texts.entry(file).or_insert_with(|| {
            let bytes = fs::read(&self.files[file].path).unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        })
    }

    /// The name that starts at a place.
    pub(crate) fn name(&mut self, file: usize, spot: Spot) -> String {
        let text = self.text(file);
        let line = usize::try_from(spot.line).unwrap_or(usize::MAX);
        let column = usize::try_from(spot.column).unwrap_or(usize::MAX);
        let line = text.lines().nth(line.saturating_sub(1)).unwrap_or_default();
        line.chars()
            .skip(column.saturating_sub(1))
            .take_while(|&letter| letter.is_alphanumeric() || matches!(letter, '_' | '$'))
            .collect()
    }
}
