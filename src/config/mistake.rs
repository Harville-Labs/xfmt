use std::{fmt, ops::Range};

use toml::Spanned;

/// What is wrong in an `xfmt.toml`, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mistake {
    pub(crate) range: Range<usize>,
    pub(crate) message: String,
    /// The message with the lines around it, for a terminal.
    pub(crate) excerpt: Option<String>,
}

impl Mistake {
    pub(crate) fn at<T>(value: &Spanned<T>, message: String) -> Self {
        Self {
            range: value.span(),
            message,
            excerpt: None,
        }
    }
}

impl fmt::Display for Mistake {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.excerpt.as_ref().unwrap_or(&self.message))
    }
}
