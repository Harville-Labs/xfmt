use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use xfmt_format::Style;
use xfmt_lint::{Limits, Rule};
use xfmt_syntax::{Syntax, for_path};

use crate::{
    authored,
    config::{self, Config, ConfigError},
    select,
};

/// How a run treats one file, as if `xfmt .` ran in `folder`.
#[derive(Debug)]
pub(crate) struct Assignment {
    pub(crate) folder: PathBuf,
    pub(crate) path: PathBuf,
    pub(crate) language: usize,
    pub(crate) syntax: &'static Syntax,
    pub(crate) allowed: Vec<Rule>,
    pub(crate) keeps_safety_comments: bool,
    pub(crate) limits: Limits,
    pub(crate) style: Style,
}

/// Finds the project that holds a file and returns how a run there treats the file, or `None` if
/// it leaves the file alone. The path has to be resolved, and `workspace` is the project of files
/// outside any other.
pub(crate) fn assign(
    file: &Path,
    workspace: Option<&Path>,
) -> Result<Option<Assignment>, ConfigError> {
    let folder = file.parent().and_then(config::project_root);
    let folder = folder.or(workspace).or(file.parent());
    let Some(folder) = folder.map(Path::to_owned) else {
        return Ok(None);
    };
    let targets = [folder];
    let config = Arc::new(Config::load(&targets)?);
    config.reject_strays_above(file)?;
    let [folder] = targets;
    let language = if file.exists() {
        find(&folder, file, &config)
    } else {
        select::language_by_name(file, &config)
    };
    let Some((language, syntax)) = language.filter(|_| !authored::is_inside_skipped_folder(file))
    else {
        return Ok(None);
    };
    let path = Path::new(".").join(file.strip_prefix(&folder).unwrap_or(file));
    Ok(Some(Assignment {
        allowed: config.allowed_rules(file),
        keeps_safety_comments: config.keeps_safety_comments,
        limits: config.limits,
        style: config.style,
        folder,
        path,
        language,
        syntax,
    }))
}

/// Treats a text that has no file yet as one in an empty project.
pub(crate) fn assign_unsaved(name: &str) -> Option<Assignment> {
    let path = PathBuf::from(name);
    let (language, syntax) = for_path(&path)?;
    Some(Assignment {
        folder: std::env::temp_dir(),
        path,
        language,
        syntax,
        allowed: Vec::new(),
        keeps_safety_comments: false,
        limits: Limits::default(),
        style: Style::default(),
    })
}

/// Resolves links in the part of a path that exists.
pub(crate) fn resolve(file: &Path) -> PathBuf {
    file.ancestors()
        .find_map(|existing| {
            let resolved = fs::canonicalize(existing).ok()?;
            let rest = file.strip_prefix(existing).ok()?;
            Some(if rest.as_os_str().is_empty() {
                resolved
            } else {
                resolved.join(rest)
            })
        })
        .unwrap_or_else(|| file.to_owned())
}

fn find(folder: &Path, file: &Path, config: &Arc<Config>) -> Option<(usize, &'static Syntax)> {
    let wanted = file.to_owned();
    let paths = [folder.to_owned()];
    let walker = select::walker(&paths, config, &Arc::default(), move |path| {
        wanted.starts_with(path)
    })?;
    walker
        .build()
        .flatten()
        .find(|entry| entry.path() == file)
        .and_then(|entry| select::language(&entry, config))
}
