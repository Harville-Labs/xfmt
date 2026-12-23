mod mistake;
mod settings;

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};

use ignore::gitignore::Gitignore;
use xfmt_format::Style;
use xfmt_lint::{Limits, Rule};

pub(crate) use self::mistake::Mistake;
use self::settings::parse;
use crate::endings::Ending;

pub(crate) const FILE_NAME: &str = "xfmt.toml";

struct Allowance {
    rule: Rule,
    paths: Gitignore,
}

struct Target {
    given: PathBuf,
    resolved: PathBuf,
}

/// The exceptions a repository makes, from the nearest `xfmt.toml`.
#[derive(Default)]
pub(crate) struct Config {
    pub(crate) keeps_safety_comments: bool,
    pub(crate) line_endings: Option<Ending>,
    pub(crate) style: Style,
    pub(crate) limits: Limits,
    root: PathBuf,
    targets: Vec<Target>,
    exclude: Option<Gitignore>,
    allowances: Vec<Allowance>,
}

#[derive(Debug)]
pub(crate) enum ConfigError {
    Unreadable(PathBuf, io::Error),
    Invalid(PathBuf, Mistake),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(path, error) => write!(formatter, "{}: {error}", path.display()),
            Self::Invalid(path, problem) => write!(formatter, "{}: {problem}", path.display()),
        }
    }
}

impl Config {
    pub(crate) fn load(paths: &[PathBuf]) -> Result<Self, ConfigError> {
        let targets = paths
            .iter()
            .map(|given| {
                let resolved = fs::canonicalize(given)
                    .map_err(|error| ConfigError::Unreadable(given.clone(), error))?;
                Ok(Target {
                    given: given.clone(),
                    resolved,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let Some(file) = targets.first().and_then(|target| find(&target.resolved)) else {
            return Ok(Self::default());
        };
        let text = fs::read_to_string(&file)
            .map_err(|error| ConfigError::Unreadable(file.clone(), error))?;
        let root = file.parent().unwrap_or(Path::new("/")).to_owned();
        parse(&text, root, targets).map_err(|mistake| ConfigError::Invalid(file, mistake))
    }

    pub(crate) fn excludes(&self, path: &Path, is_folder: bool) -> bool {
        let Some(exclude) = &self.exclude else {
            return false;
        };
        self.relative(path)
            .is_some_and(|path| covers(exclude, &path, is_folder))
    }

    pub(crate) fn allowed_rules(&self, path: &Path) -> Vec<Rule> {
        if self.allowances.is_empty() {
            return Vec::new();
        }
        let Some(path) = self.relative(path) else {
            return Vec::new();
        };
        self.allowances
            .iter()
            .filter(|allowance| covers(&allowance.paths, &path, false))
            .map(|allowance| allowance.rule)
            .collect()
    }

    fn relative(&self, path: &Path) -> Option<PathBuf> {
        self.targets.iter().find_map(|target| {
            let below = path.strip_prefix(&target.given).ok()?;
            let resolved = target.resolved.join(below);
            resolved.strip_prefix(&self.root).ok().map(Path::to_owned)
        })
    }
}

fn find(from: &Path) -> Option<PathBuf> {
    for folder in from.ancestors() {
        let file = folder.join(FILE_NAME);
        if file.is_file() {
            return Some(file);
        }
        if folder.join(".git").exists() {
            return None;
        }
    }
    None
}

/// Returns what is wrong with the text of an `xfmt.toml`.
pub(crate) fn mistake_in(text: &str) -> Option<Mistake> {
    parse(text, PathBuf::new(), Vec::new()).err()
}

/// Returns the folder whose rules apply to a file: the nearest one with an `xfmt.toml`, or else
/// the repository.
pub(crate) fn project_folder(file: &Path) -> Option<&Path> {
    project_root(file.parent()?)
}

/// Returns the project that a path is part of, or that it is.
pub(crate) fn project_root(path: &Path) -> Option<&Path> {
    path.ancestors()
        .find(|folder| folder.join(FILE_NAME).is_file() || folder.join(".git").exists())
}

fn covers(globs: &Gitignore, path: &Path, is_folder: bool) -> bool {
    globs
        .matched_path_or_any_parents(path, is_folder)
        .is_ignore()
}
