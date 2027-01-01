use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{
    config::{self, Config, ConfigError},
    surroundings::Skipped,
};

/// The paths of a run that are in one project, with its settings.
pub(crate) struct Project {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) config: Config,
    /// Whether the command names the project, and not just a folder around it.
    pub(crate) is_named: bool,
}

impl Project {
    fn new(paths: Vec<PathBuf>, is_named: bool) -> Result<Self, ConfigError> {
        let config = Config::load(&paths)?;
        Ok(Self {
            paths,
            config,
            is_named,
        })
    }
}

/// The projects that a run still has to go through, by their root. Paths outside any project
/// come first, and a project comes before those inside it.
pub(crate) struct Projects(BTreeMap<Option<PathBuf>, Project>);

impl Projects {
    pub(crate) fn of(paths: &[PathBuf]) -> Result<Self, ConfigError> {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for path in paths {
            groups.entry(root(path)?).or_default().push(path.clone());
        }
        let projects = groups
            .into_iter()
            .map(|(root, paths)| Ok((root, Project::new(paths, true)?)));
        projects.collect::<Result<_, _>>().map(Self)
    }

    pub(crate) fn next(&mut self) -> Option<Project> {
        self.0.pop_first().map(|(_, project)| project)
    }

    /// Adds a project that a walk came across.
    pub(crate) fn add(&mut self, folder: PathBuf) -> Result<(), ConfigError> {
        let root = root(&folder)?;
        let known = self.0.remove(&root);
        let is_named = known.as_ref().is_some_and(|project| project.is_named);
        let mut paths = known.map(|project| project.paths).unwrap_or_default();
        paths.push(folder);
        self.0.insert(root, Project::new(paths, is_named)?);
        Ok(())
    }
}

fn root(path: &Path) -> Result<Option<PathBuf>, ConfigError> {
    let resolved = config::resolve(path)?;
    Ok(config::project_root(&resolved).map(Path::to_owned))
}

/// What a walk through one project came across that isn't part of it.
#[derive(Default)]
pub(crate) struct Nested {
    projects: Mutex<BTreeSet<PathBuf>>,
    /// What is wrong in the settings of subfolders.
    mistakes: Mutex<Vec<ConfigError>>,
    has_mistake: AtomicBool,
    skipped: Mutex<Skipped>,
}

impl Nested {
    /// Whether the walk has to stay out of a folder, because it is another project or there is a
    /// mistake in its `xfmt.toml`.
    pub(crate) fn claims(&self, folder: &Path, config: &Config) -> bool {
        let is_project = folder.join(".git").exists()
            || config.root().is_none() && folder.join(config::FILE_NAME).is_file();
        if is_project {
            lock(&self.projects).insert(folder.to_owned());
            return true;
        }
        let Err(mistake) = config.check_folder(folder) else {
            return false;
        };
        lock(&self.mistakes).push(mistake);
        self.has_mistake.store(true, Ordering::Relaxed);
        true
    }

    /// Notes a file or folder that the run doesn't read.
    pub(crate) fn skip(&self, path: &Path, is_file: bool) {
        lock(&self.skipped).add(path, is_file);
    }

    pub(crate) fn take_skipped(&self) -> Skipped {
        std::mem::take(&mut lock(&self.skipped))
    }

    pub(crate) fn has_mistake(&self) -> bool {
        self.has_mistake.load(Ordering::Relaxed)
    }

    pub(crate) fn take_projects(&self) -> BTreeSet<PathBuf> {
        std::mem::take(&mut lock(&self.projects))
    }

    pub(crate) fn take_mistakes(&self) -> Vec<ConfigError> {
        std::mem::take(&mut lock(&self.mistakes))
    }
}

fn lock<T>(folders: &Mutex<T>) -> MutexGuard<'_, T> {
    folders.lock().unwrap_or_else(PoisonError::into_inner)
}
