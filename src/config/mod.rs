mod checks;
mod design;
mod environment;
mod hints;
mod inner;
mod languages;
mod layers;
mod mistake;
mod part;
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
use self::{
    hints::Hints,
    inner::{Chain, Inner},
    layers::Layers,
    part::{OwnNames, Part},
    settings::{parse, parse_inner},
};
use crate::{check::Check, endings::Ending};

pub(crate) const FILE_NAME: &str = "xfmt.toml";

struct Target {
    given: PathBuf,
    resolved: PathBuf,
}

/// The exceptions a project makes, from the `xfmt.toml` at its root and those in its subfolders.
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
    /// What the file at the root says about the files of the project.
    part: Part,
    inner: Inner,
    names: OwnNames,
    root: Option<PathBuf>,
    targets: Vec<Target>,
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
            config.check_above(&target.resolved)?;
        }
        Ok(config)
    }

    pub(crate) fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// Fails if there is a mistake in an `xfmt.toml` between the root and a resolved path.
    pub(crate) fn check_above(&self, path: &Path) -> Result<(), ConfigError> {
        let below = self.root.as_ref();
        let below = below.and_then(|root| path.strip_prefix(root).ok());
        let folder = if path.is_dir() {
            below
        } else {
            below.and_then(Path::parent)
        };
        folder.map_or(Ok(()), |folder| self.chain(folder).result())
    }

    /// Fails if there is a mistake in the `xfmt.toml` of a folder that the run came across.
    pub(crate) fn check_folder(&self, folder: &Path) -> Result<(), ConfigError> {
        let folder = self.relative(folder);
        folder.map_or(Ok(()), |folder| self.chain(&folder).result())
    }

    /// Returns what the files below the root say about a folder, which is a path from there.
    fn chain(&self, folder: &Path) -> Arc<Chain> {
        let root = self.root.as_ref();
        root.map(|root| self.inner.of(folder, root, &self.part, &self.names))
            .unwrap_or_default()
    }

    /// Returns what the files below the root say about a path from there.
    fn chain_above(&self, path: Option<&Path>) -> Arc<Chain> {
        let folder = path.and_then(Path::parent);
        folder.map(|folder| self.chain(folder)).unwrap_or_default()
    }

    pub(crate) fn excludes(&self, path: &Path, is_folder: bool) -> bool {
        self.relative(path).is_some_and(|path| {
            self.part.excludes(&path, is_folder)
                || self.chain_above(Some(&path)).excludes(&path, is_folder)
        })
    }

    /// Returns the rules that a file may break. Without a syntax, its name tells the language.
    pub(crate) fn allowed_rules(&self, file: &Path, syntax: Option<&Syntax>) -> Vec<Rule> {
        let path = self.relative(file);
        let path = path.as_deref();
        let mut rules = self.part.allowed_rules(file, syntax, path);
        for (folder, part) in &self.chain_above(path).parts {
            let path = path.and_then(|path| path.strip_prefix(folder).ok());
            rules.append(&mut part.allowed_rules(file, syntax, path));
        }
        rules
    }

    /// Whether a file, by its path from the root, may break a check or a layer of the project.
    pub(crate) fn allows_own(&self, name: &str, path: &Path) -> bool {
        let chain = self.chain_above(Some(path));
        let mut inner = chain.parts.iter();
        self.part.allows_own(name, path)
            || inner.any(|(folder, part)| {
                let path = path.strip_prefix(folder);
                path.is_ok_and(|path| part.allows_own(name, path))
            })
    }

    pub(crate) fn checks(&self) -> &[Arc<Check>] {
        &self.checks
    }

    /// Whether a check or a layer has this name.
    pub(crate) fn has_check(&self, name: &str) -> bool {
        self.names.contains(name)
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
            .filter(|check| check.applies_to(&path, syntax))
            .filter(|check| !self.allows_own(&check.name, &path));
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
    /// those of its path before both. Of several overrides, the last one wins for each key, and
    /// an `xfmt.toml` closer to the file wins over those further out.
    pub(crate) fn settings(&self, file: &Path, syntax: Option<&Syntax>) -> PathSettings {
        let mut settings = self.defaults;
        let path = self.relative(file);
        let path = path.as_deref();
        self.part.apply(&mut settings, file, syntax, path);
        for (folder, part) in &self.chain_above(path).parts {
            let path = path.and_then(|path| path.strip_prefix(folder).ok());
            part.apply(&mut settings, file, syntax, path);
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
        Some(root) if root != folder => {
            let names = Config::load(&[root.to_owned()]).ok()?.names;
            parse_inner(text, &names, &root.join(FILE_NAME)).err()
        }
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
