use std::{
    collections::BTreeSet,
    fmt, fs, io,
    num::NonZero,
    ops::{Range, RangeInclusive},
    path::{Path, PathBuf},
};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::Deserialize;
use toml::Spanned;
use xfmt_format::Style;
use xfmt_lint::{Limits, Rule};

use crate::endings::Ending;

pub(crate) const FILE_NAME: &str = "xfmt.toml";

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Settings {
    #[serde(default)]
    safety_comments: bool,
    line_endings: Option<Ending>,
    indent_width: Option<Spanned<i64>>,
    line_width: Option<Spanned<i64>>,
    #[serde(default)]
    limits: LimitSettings,
    #[serde(default)]
    exclude: Vec<Spanned<String>>,
    #[serde(default)]
    allow: Vec<AllowSettings>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct LimitSettings {
    file_lines: Option<NonZero<usize>>,
    nesting: Option<NonZero<usize>>,
    function_lines: Option<NonZero<usize>>,
    parameters: Option<NonZero<usize>>,
}

impl LimitSettings {
    fn limits(&self) -> Limits {
        let default = Limits::default();
        Limits {
            file_lines: self.file_lines.map_or(default.file_lines, NonZero::get),
            nesting: self.nesting.map_or(default.nesting, NonZero::get),
            function_lines: self
                .function_lines
                .map_or(default.function_lines, NonZero::get),
            parameters: self.parameters.map_or(default.parameters, NonZero::get),
            ..default
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowSettings {
    rule: Spanned<String>,
    paths: Spanned<Vec<Spanned<String>>>,
    reason: Spanned<String>,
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

/// What is wrong in an `xfmt.toml`, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mistake {
    pub(crate) range: Range<usize>,
    pub(crate) message: String,
    /// The message with the lines around it, for a terminal.
    excerpt: Option<String>,
}

impl Mistake {
    fn at<T>(value: &Spanned<T>, message: String) -> Self {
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

fn parse(text: &str, root: PathBuf, targets: Vec<Target>) -> Result<Config, Mistake> {
    let settings: Settings = toml::from_str(text).map_err(|error| Mistake {
        range: error.span().unwrap_or_default(),
        message: error.message().to_owned(),
        excerpt: Some(error.to_string()),
    })?;
    let style = style(&settings)?;
    let exclude = globs(&settings.exclude)?;
    let allowances = settings
        .allow
        .iter()
        .map(|allow| {
            let name = allow.rule.get_ref();
            let rule = Rule::from_name(name)
                .ok_or_else(|| Mistake::at(&allow.rule, unknown_rule(name)))?;
            if allow.reason.get_ref().trim().is_empty() {
                let message = format!("The exception for `{name}` needs a reason.");
                return Err(Mistake::at(&allow.reason, message));
            }
            if allow.paths.get_ref().is_empty() {
                let message = format!("The exception for `{name}` needs at least one path.");
                return Err(Mistake::at(&allow.paths, message));
            }
            Ok(Allowance {
                rule,
                paths: globs(allow.paths.get_ref())?,
            })
        })
        .collect::<Result<_, Mistake>>()?;
    Ok(Config {
        keeps_safety_comments: settings.safety_comments,
        line_endings: settings.line_endings,
        style,
        limits: Limits {
            line_width: style.line_width,
            ..settings.limits.limits()
        },
        root,
        targets,
        exclude: Some(exclude),
        allowances,
    })
}

fn style(settings: &Settings) -> Result<Style, Mistake> {
    let default = Style::default();
    let indent_width = settings
        .indent_width
        .as_ref()
        .map(|width| within("indent-width", width, &Style::INDENT_WIDTHS))
        .transpose()?;
    let line_width = settings
        .line_width
        .as_ref()
        .map(|width| within("line-width", width, &Style::LINE_WIDTHS))
        .transpose()?;
    Ok(Style {
        indent_width,
        line_width: line_width.unwrap_or(default.line_width),
        ..default
    })
}

fn within(
    key: &str,
    value: &Spanned<i64>,
    allowed: &RangeInclusive<usize>,
) -> Result<usize, Mistake> {
    usize::try_from(*value.get_ref())
        .ok()
        .filter(|value| allowed.contains(value))
        .ok_or_else(|| {
            let (least, most) = (allowed.start(), allowed.end());
            let message = format!("`{key}` has to be a number from {least} to {most}.");
            Mistake::at(value, message)
        })
}

fn globs(patterns: &[Spanned<String>]) -> Result<Gitignore, Mistake> {
    let mut builder = GitignoreBuilder::new("");
    for pattern in patterns {
        builder
            .add_line(None, pattern.get_ref())
            .map_err(|error| Mistake::at(pattern, error.to_string()))?;
    }
    builder.build().map_err(|error| Mistake {
        range: 0..0,
        message: error.to_string(),
        excerpt: None,
    })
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
