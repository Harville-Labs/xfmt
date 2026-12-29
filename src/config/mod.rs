mod checks;
mod design;
mod environment;
mod hints;
mod languages;
mod layers;
mod mistake;
mod paths;
mod settings;
mod version;

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use ignore::gitignore::Gitignore;
use xfmt_lint::Rule;
use xfmt_repo::DesignSettings;
use xfmt_syntax::Syntax;

pub(crate) use self::{
    environment::{base_from_environment, read as read_variable},
    mistake::Mistake,
    paths::PathSettings,
};
use self::{hints::Hints, languages::Language, layers::Layers, paths::Override, settings::parse};
use crate::{authored, check::Check, endings::Ending};

pub(crate) const FILE_NAME: &str = "xfmt.toml";

struct Allowance {
    rule: Rule,
    paths: Gitignore,
}

struct Target {
    given: PathBuf,
    resolved: PathBuf,
}

/// The exceptions a project makes, from the `xfmt.toml` at its root.
#[derive(Default)]
pub(crate) struct Config {
    pub(crate) keeps_safety_comments: bool,
    /// Whether to compare a branch with where it starts.
    pub(crate) guards_checks: bool,
    pub(crate) line_endings: Option<Ending>,
    pub(crate) hints: Hints,
    pub(crate) design: DesignSettings,
    pub(crate) layers: Layers,
    defaults: PathSettings,
    languages: Vec<Language>,
    overrides: Vec<Override>,
    root: Option<PathBuf>,
    targets: Vec<Target>,
    exclude: Option<Gitignore>,
    allowances: Vec<Allowance>,
    checks: Vec<Arc<Check>>,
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
    /// Reads the settings for some paths, which have to be in the same project.
    pub(crate) fn load(paths: &[PathBuf]) -> Result<Self, ConfigError> {
        let targets = paths
            .iter()
            .map(|given| {
                Ok(Target {
                    given: given.clone(),
                    resolved: resolve(given)?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let root = targets
            .first()
            .and_then(|first| project_root(&first.resolved));
        let Some(root) = root.map(Path::to_owned) else {
            return Ok(Self::default());
        };
        let file = root.join(FILE_NAME);
        let mut config = match fs::read_to_string(&file) {
            Ok(text) => {
                parse(&text).map_err(|mistake| ConfigError::Invalid(file.clone(), mistake))?
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => return Err(ConfigError::Unreadable(file, error)),
        };
        config.root = Some(root);
        config.targets = targets;
        for target in &config.targets {
            config.reject_strays_above(&target.resolved)?;
        }
        Ok(config)
    }

    pub(crate) fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// Fails if a resolved path is below an `xfmt.toml` that isn't the project's.
    pub(crate) fn reject_strays_above(&self, path: &Path) -> Result<(), ConfigError> {
        let Some(root) = &self.root else {
            return Ok(());
        };
        let mut folders = path.ancestors().take_while(|folder| folder != root);
        let stray = folders.find(|folder| {
            let file = folder.join(FILE_NAME);
            let below = folder.strip_prefix(root).unwrap_or(folder);
            let is_excluded = || {
                let exclude = self.exclude.as_ref();
                exclude.is_some_and(|exclude| covers(exclude, below, true))
            };
            file.is_file() && !is_excluded() && !authored::is_inside_skipped_folder(&file)
        });
        stray.map_or(Ok(()), |folder| Err(self.stray(folder)))
    }

    /// Returns what to say about a folder with an `xfmt.toml` that isn't the project's.
    pub(crate) fn stray(&self, folder: &Path) -> ConfigError {
        let folder = resolve(folder).unwrap_or_else(|_| folder.to_owned());
        let root = self.root.as_deref().unwrap_or(Path::new("/"));
        ConfigError::Invalid(folder.join(FILE_NAME), Mistake::stray(&folder, root))
    }

    pub(crate) fn excludes(&self, path: &Path, is_folder: bool) -> bool {
        let Some(exclude) = &self.exclude else {
            return false;
        };
        self.relative(path)
            .is_some_and(|path| covers(exclude, &path, is_folder))
    }

    /// Returns the rules that a file may break. Without a syntax, its name tells the language.
    pub(crate) fn allowed_rules(&self, path: &Path, syntax: Option<&Syntax>) -> Vec<Rule> {
        let language = languages::of(&self.languages, path, syntax);
        let mut rules = language.map_or_else(Vec::new, |language| language.allowed.clone());
        if self.allowances.is_empty() {
            return rules;
        }
        if let Some(path) = self.relative(path) {
            let covering = self.allowances.iter();
            let covering = covering.filter(|allowance| covers(&allowance.paths, &path, false));
            rules.extend(covering.map(|allowance| allowance.rule));
        }
        rules
    }

    pub(crate) fn checks(&self) -> &[Arc<Check>] {
        &self.checks
    }

    /// Whether a check or a layer has this name.
    pub(crate) fn has_check(&self, name: &str) -> bool {
        self.checks.iter().any(|check| check.name == name)
            || self.layers.notes.iter().any(|layer| layer.name == name)
    }

    /// Returns the checks that a file has to pass, and notes that they have a file.
    pub(crate) fn checks_of(&self, path: &Path, syntax: Option<&Syntax>) -> Vec<&Arc<Check>> {
        if self.checks.is_empty() {
            return Vec::new();
        }
        let Some(path) = self.relative(path) else {
            return Vec::new();
        };
        let checks = self
            .checks
            .iter()
            .filter(|check| check.applies_to(&path, syntax));
        checks.collect()
    }

    /// Returns how to print a path from the root, if it is one of those that the run is about.
    pub(crate) fn shown(&self, path: &Path) -> Option<PathBuf> {
        let resolved = self.root.as_ref()?.join(path);
        self.targets.iter().find_map(|target| {
            let below = resolved.strip_prefix(&target.resolved).ok()?;
            Some(if below.as_os_str().is_empty() {
                target.given.clone()
            } else {
                target.given.join(below)
            })
        })
    }

    /// Whether the run is about the whole project.
    pub(crate) fn is_whole(&self) -> bool {
        let targets = self.targets.iter().map(|target| &target.resolved);
        let mut roots = targets.zip(&self.root);
        roots.any(|(target, root)| root.starts_with(target))
    }

    /// Returns the settings of a file. Those of its language come before the general ones, and
    /// those of its path before both. Of several overrides, the last one wins for each key.
    pub(crate) fn settings(&self, path: &Path, syntax: Option<&Syntax>) -> PathSettings {
        let mut settings = self.defaults;
        if let Some(language) = languages::of(&self.languages, path, syntax) {
            language.changes.apply(&mut settings);
        }
        if !self.overrides.is_empty()
            && let Some(path) = self.relative(path)
        {
            for entry in &self.overrides {
                if covers(&entry.paths, &path, false) {
                    entry.changes.apply(&mut settings);
                }
            }
        }
        settings
    }

    /// Returns the path from the root of the project.
    pub(crate) fn relative(&self, path: &Path) -> Option<PathBuf> {
        let root = self.root.as_ref()?;
        self.targets.iter().find_map(|target| {
            let below = path.strip_prefix(&target.given).ok()?;
            let resolved = target.resolved.join(below);
            resolved.strip_prefix(root).ok().map(Path::to_owned)
        })
    }
}

/// Returns what is wrong with the text of an `xfmt.toml`.
pub(crate) fn mistake_in(file: &Path, text: &str) -> Option<Mistake> {
    let folder = file.parent()?;
    match project_root(folder) {
        Some(root) if root != folder => Some(Mistake::stray(folder, root)),
        _ => parse(text).err(),
    }
}

/// Returns the project that a resolved path is part of, or that it is: the nearest repository, or
/// without one, the outermost folder with an `xfmt.toml`.
pub(crate) fn project_root(path: &Path) -> Option<&Path> {
    let mut folders = path.ancestors();
    folders
        .find(|folder| folder.join(".git").exists())
        .or_else(|| {
            let with_settings = |folder: &&Path| folder.join(FILE_NAME).is_file();
            path.ancestors().filter(with_settings).last()
        })
}

pub(crate) fn resolve(path: &Path) -> Result<PathBuf, ConfigError> {
    fs::canonicalize(path).map_err(|error| ConfigError::Unreadable(path.to_owned(), error))
}

pub(crate) fn covers(globs: &Gitignore, path: &Path, is_folder: bool) -> bool {
    globs
        .matched_path_or_any_parents(path, is_folder)
        .is_ignore()
}
