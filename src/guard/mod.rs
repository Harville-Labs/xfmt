//! Compares a branch with where it starts, and finds tests and settings that check less now.

mod excuse;
mod git;
mod settings;
mod strictness;
mod tests;

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use xfmt_lint::{Rule, Spot, holds_tests};
use xfmt_repo::{Known, Work, in_parallel};
use xfmt_syntax::{Scanner, for_path};

use self::{excuse::Excuses, git::Base, tests::File};
use crate::{
    Report, authored,
    config::{Config, FILE_NAME},
    file::Line,
};

const LARGEST_FILE: usize = 2_000_000;

/// Something that checks less than it did.
pub(crate) struct Weakening {
    pub(crate) spot: Spot,
    pub(crate) message: String,
}

impl Weakening {
    fn at(spot: Spot, message: String) -> Self {
        Self { spot, message }
    }
}

const START: Spot = Spot { line: 1, column: 1 };

/// A file before and after.
struct Change {
    path: PathBuf,
    old: Option<Vec<u8>>,
    new: Option<Vec<u8>>,
}

type Found = BTreeMap<PathBuf, Vec<Weakening>>;

/// Adds what the branch weakened. `base` names where it starts, if somebody gave that. If nobody
/// did and Git can't tell, it says so once and finds nothing.
pub(crate) fn check(report: &mut Report, config: &Config, base: Option<&str>) {
    let Some(root) = config.root().filter(|_| config.is_whole()) else {
        return;
    };
    let found = Base::find(root, base).and_then(|base| {
        let changes = changes(root, &base, config).ok_or("Git can't list what changed.")?;
        let excuses = Excuses::read(&base.messages());
        Ok((changes, excuses))
    });
    let (changes, excuses) = match found {
        Ok(found) => found,
        Err(problem) if base.is_some() => return report.errors.push(problem),
        Err(problem) => {
            eprintln!("xfmt: `weakened-check` compared nothing, because {problem}");
            return;
        }
    };
    let mut found = Found::new();
    for change in &changes {
        let weakenings = settings::check(change, &outer_settings(root, &change.path));
        found
            .entry(change.path.clone())
            .or_default()
            .extend(weakenings);
    }
    let mentions = mentions(&report.known, config);
    tests::check(&files(&changes), &mentions, &mut found);
    for (path, weakenings) in found {
        let shown = config.shown(&path).unwrap_or_else(|| path.clone());
        let is_allowed = !path.ends_with(FILE_NAME)
            && config
                .allowed_rules(&shown, None)
                .contains(&Rule::WeakenedCheck);
        if weakenings.is_empty() || is_allowed || excuses.cover(&path) {
            continue;
        }
        let lines = weakenings.into_iter().map(|weakening| Line {
            spot: weakening.spot,
            rule: Rule::WeakenedCheck.name().into(),
            message: format!(
                "{} Undo it, or put `{} {} REASON` in a commit message.",
                weakening.message,
                excuse::MARK,
                path.display()
            )
            .into(),
        });
        report.add(shown, lines.collect());
    }
}

fn changes(root: &Path, base: &Base, config: &Config) -> Option<Vec<Change>> {
    let mut entries = base.entries()?;
    entries.retain(|entry| {
        let path = root.join(&entry.path);
        let is_settings = entry.path.ends_with(FILE_NAME);
        let counted = if is_settings {
            entry.path.parent()
        } else {
            Some(entry.path.as_path())
        };
        let shown = counted.and_then(|counted| config.shown(counted));
        let is_own = entry.path == Path::new(FILE_NAME)
            || !(authored::is_inside_skipped_folder(&entry.path)
                || shown.is_some_and(|shown| config.excludes(&shown, is_settings)));
        is_own && !path.is_dir() && (reads_tests(&entry.path) || settings::knows(&entry.path))
    });
    let old = base.read(&entries)?;
    let changes = entries.into_iter().zip(old).map(|(entry, old)| Change {
        new: fs::read(root.join(&entry.path)).ok(),
        path: entry.path,
        old,
    });
    Some(changes.collect())
}

/// Reads the `xfmt.toml` files in the folders around the one at a path, the closest first.
fn outer_settings(root: &Path, path: &Path) -> Vec<String> {
    if !path.ends_with(FILE_NAME) {
        return Vec::new();
    }
    let folders = path.ancestors().skip(2);
    let texts = folders.map(|folder| fs::read_to_string(root.join(folder).join(FILE_NAME)));
    texts.flatten().collect()
}

fn reads_tests(path: &Path) -> bool {
    for_path(path).is_some_and(|(_, syntax)| {
        matches!(
            syntax.name,
            "Python" | "TypeScript" | "Go" | "Rust" | "Swift"
        )
    })
}

/// Every name in the code of the repository that isn't for tests.
fn mentions(known: &[Known], config: &Config) -> HashSet<u32> {
    let code = known.iter().filter(|file| {
        let path = config.relative(&file.shown);
        !path.is_some_and(|path| holds_tests(&path))
    });
    let mentions = code.flat_map(|file| file.summary.mentions.iter().copied());
    mentions.collect()
}

fn files(changes: &[Change]) -> Vec<File> {
    let code: Vec<_> = changes
        .iter()
        .filter(|change| reads_tests(&change.path))
        .collect();
    let read = in_parallel(code.len(), Work::Reads, |range| {
        let files = code[range].iter().map(|change| File {
            path: change.path.clone(),
            is_for_tests: holds_tests(&change.path),
            old: change
                .old
                .as_deref()
                .and_then(|text| cases(&change.path, text)),
            new: change
                .new
                .as_deref()
                .and_then(|text| cases(&change.path, text)),
        });
        files.collect::<Vec<_>>()
    });
    read.into_iter().flatten().collect()
}

fn cases(path: &Path, text: &[u8]) -> Option<xfmt_lint::Cases> {
    if text.len() > LARGEST_FILE {
        return None;
    }
    let (_, syntax) = for_path(path)?;
    let mut spans = Vec::new();
    Scanner::new(syntax).scan(text, |span| spans.push(span));
    Some(xfmt_lint::Cases::read(syntax, text, &spans))
}
