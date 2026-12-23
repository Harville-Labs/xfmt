use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use ignore::WalkState;
use xfmt_syntax::Syntax;

use crate::{config::Config, projects::Nested, select, surroundings::Skipped};

/// The files of a project, for a run on a part of it.
#[derive(Default)]
pub(crate) struct Listing {
    /// The folder that they are in, without links on the way to it.
    pub(crate) root: PathBuf,
    /// The files that xfmt reads, each with the index of its language.
    pub(crate) files: Vec<(PathBuf, usize)>,
    /// What it leaves out.
    pub(crate) skipped: Skipped,
}

impl Listing {
    /// Lists the files, and lets `look` have a glance at each one.
    pub(crate) fn walk(root: &Path, look: impl Fn(&Path, &Syntax) + Sync) -> Option<Self> {
        let paths = [root.to_owned()];
        let config = Arc::new(Config::load(&paths).ok()?);
        let nested = Arc::new(Nested::default());
        let mut builder = select::walker(&paths, &config, &nested, |_| true)?;
        let files = Mutex::new(Vec::new());
        builder.threads(std::thread::available_parallelism().map_or(1, usize::from));
        builder.build_parallel().run(|| {
            Box::new(|entry| {
                if let Ok(entry) = entry
                    && let Some((language, syntax)) = select::language(&entry, &config)
                {
                    look(entry.path(), syntax);
                    let mut files = files.lock().unwrap_or_else(PoisonError::into_inner);
                    files.push((entry.into_path(), language));
                }
                WalkState::Continue
            })
        });
        Some(Self {
            root: root.to_owned(),
            files: files.into_inner().unwrap_or_else(PoisonError::into_inner),
            skipped: nested.take_skipped(),
        })
    }
}
