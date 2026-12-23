use std::{fmt, ops::Range, path::Path};

use toml::Spanned;

use super::FILE_NAME;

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

    /// An `xfmt.toml` in a folder of a project that has its settings at the root.
    pub(crate) fn stray(folder: &Path, root: &Path) -> Self {
        let below = folder.strip_prefix(root).unwrap_or(folder).display();
        let file = root.join(FILE_NAME);
        let message = format!(
            "A repository has one {FILE_NAME}, at its root. Move these settings into {}, below an \
             `[[override]]` with `paths = [\"/{below}/\"]`, and delete this file.",
            file.display()
        );
        Self {
            range: 0..0,
            message,
            excerpt: None,
        }
    }
}

impl From<toml::de::Error> for Mistake {
    fn from(error: toml::de::Error) -> Self {
        Self {
            range: error.span().unwrap_or_default(),
            message: error.message().to_owned(),
            excerpt: Some(error.to_string()),
        }
    }
}

impl fmt::Display for Mistake {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.excerpt.as_ref().unwrap_or(&self.message))
    }
}
