use std::{
    collections::BTreeSet,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::Deserialize;
use xfmt_lint::Rule;

const FILE_NAME: &str = "xfmt.toml";

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default)]
    allow: Vec<AllowSettings>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowSettings {
    rule: String,
    paths: Vec<String>,
    reason: String,
}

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
    root: PathBuf,
    targets: Vec<Target>,
    exclude: Option<Gitignore>,
    allowances: Vec<Allowance>,
}

#[derive(Debug)]
pub(crate) enum ConfigError {
    Unreadable(PathBuf, io::Error),
    Invalid(PathBuf, String),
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
        parse(&text, root, targets).map_err(|problem| ConfigError::Invalid(file, problem))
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

fn parse(text: &str, root: PathBuf, targets: Vec<Target>) -> Result<Config, String> {
    let settings: Settings = toml::from_str(text).map_err(|error| error.to_string())?;
    let exclude = globs(&settings.exclude)?;
    let allowances = settings
        .allow
        .iter()
        .map(|allow| {
            let rule = Rule::from_name(&allow.rule).ok_or_else(|| unknown_rule(&allow.rule))?;
            if allow.reason.trim().is_empty() {
                return Err(format!(
                    "The exception for `{}` needs a reason.",
                    allow.rule
                ));
            }
            if allow.paths.is_empty() {
                return Err(format!(
                    "The exception for `{}` needs at least one path.",
                    allow.rule
                ));
            }
            Ok(Allowance {
                rule,
                paths: globs(&allow.paths)?,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Config {
        root,
        targets,
        exclude: Some(exclude),
        allowances,
    })
}

fn globs(patterns: &[String]) -> Result<Gitignore, String> {
    let mut builder = GitignoreBuilder::new("");
    for pattern in patterns {
        builder
            .add_line(None, pattern)
            .map_err(|error| error.to_string())?;
    }
    builder.build().map_err(|error| error.to_string())
}

fn covers(globs: &Gitignore, path: &Path, is_folder: bool) -> bool {
    globs
        .matched_path_or_any_parents(path, is_folder)
        .is_ignore()
}

fn unknown_rule(name: &str) -> String {
    let names: BTreeSet<_> = Rule::ALL.iter().map(|rule| rule.name()).collect();
    let names: Vec<_> = names.into_iter().collect();
    format!(
        "There is no rule called `{name}`. The rules are {}.",
        names.join(", ")
    )
}
