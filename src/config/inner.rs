use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
};

use super::{
    ConfigError, FILE_NAME,
    mistake::Mistake,
    part::{OwnNames, Part},
    settings::parse_inner,
};
use crate::authored;

/// The `xfmt.toml` files below the one at the root, read when a file in their folder comes up.
#[derive(Default)]
pub(super) struct Inner {
    folders: RwLock<HashMap<PathBuf, Arc<Chain>>>,
}

/// The files that count for a folder, the outermost first.
#[derive(Default, Clone)]
pub(super) struct Chain {
    /// Each with its folder from the root.
    pub(super) parts: Vec<(PathBuf, Arc<Part>)>,
    pub(super) mistake: Option<(PathBuf, Mistake)>,
}

impl Chain {
    pub(super) fn result(&self) -> Result<(), ConfigError> {
        self.mistake.as_ref().map_or(Ok(()), |(file, mistake)| {
            Err(ConfigError::Invalid(file.clone(), mistake.clone()))
        })
    }

    pub(super) fn excludes(&self, path: &Path, is_folder: bool) -> bool {
        self.parts.iter().any(|(folder, part)| {
            let below = path.strip_prefix(folder);
            below.is_ok_and(|path| part.excludes(path, is_folder))
        })
    }
}

impl Inner {
    /// Returns what counts for the files of a folder, which is a path from the root.
    pub(super) fn of(
        &self,
        folder: &Path,
        root: &Path,
        outermost: &Part,
        names: &OwnNames,
    ) -> Arc<Chain> {
        let known = self.folders.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(chain) = known.get(folder) {
            return Arc::clone(chain);
        }
        drop(known);
        let Some(parent) = folder.parent() else {
            return Arc::default();
        };
        let outer = self.of(parent, root, outermost, names);
        let chain = read(folder, root, outermost, names, &outer).map_or(outer, Arc::new);
        let mut known = self.folders.write().unwrap_or_else(PoisonError::into_inner);
        known.insert(folder.to_owned(), Arc::clone(&chain));
        chain
    }
}

/// Returns the chain of a folder if it differs from the one around it.
fn read(
    folder: &Path,
    root: &Path,
    outermost: &Part,
    names: &OwnNames,
    outer: &Chain,
) -> Option<Chain> {
    if outer.mistake.is_some() {
        return None;
    }
    let file = root.join(folder).join(FILE_NAME);
    let text = match fs::read_to_string(&file) {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return None;
        }
        text => text,
    };
    let is_left_out = outermost.excludes(folder, true)
        || outer.excludes(folder, true)
        || authored::is_inside_skipped_folder(&file)
        || root.join(folder).join(".git").exists();
    if is_left_out {
        return None;
    }
    let part = text
        .map_err(|error| Mistake::whole(error.to_string()))
        .and_then(|text| parse_inner(&text, names, &root.join(FILE_NAME)));
    let mut chain = outer.clone();
    match part {
        Ok(part) => chain.parts.push((folder.to_owned(), Arc::new(part))),
        Err(mistake) => chain.mistake = Some((file, mistake)),
    }
    Some(chain)
}
