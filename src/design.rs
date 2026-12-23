//! Gathers the style sheets that decide which classes a component can use.

use std::path::{Path, PathBuf};

use xfmt_repo::Styles;
use xfmt_syntax::LANGUAGES;

use crate::{config::Config, surroundings::portable};

const OTHER_STYLES: &[&str] = &["scss", "sass", "less", "styl", "pcss", "postcss"];

/// Whether a file can use classes that a style sheet elsewhere declares.
pub(crate) fn has_markup(path: &Path) -> bool {
    let ending = path.extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|ending| matches!(ending, "svelte" | "vue" | "tsx" | "jsx"))
}

/// Adds the style sheets that a run on a part of a repository doesn't cover.
pub(crate) fn add_unread(files: &[(PathBuf, usize)], sheets: &mut Vec<(String, bool)>) {
    let is_css = |language: &usize| LANGUAGES[*language].name == "CSS";
    let found = files.iter().filter(|(_, language)| is_css(language));
    sheets.extend(found.map(|(path, _)| (portable(path), true)));
}

pub(crate) fn styles(
    mut sheets: Vec<(String, bool)>,
    skipped: &[PathBuf],
    config: &Config,
    resolve: impl Fn(&Path) -> String,
) -> Styles {
    sheets.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    sheets.dedup_by(|left, right| left.0 == right.0);
    let others = skipped.iter().filter(|path| {
        let ending = path.extension().and_then(|ending| ending.to_str());
        ending.is_some_and(|ending| OTHER_STYLES.contains(&ending))
    });
    Styles {
        sheets,
        others: others.map(|path| resolve(path)).collect(),
        settings: config.design.clone(),
    }
}
