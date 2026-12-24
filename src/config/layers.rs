use std::path::Path;

use ignore::gitignore::Gitignore;
use serde::Deserialize;
use toml::Spanned;
use xfmt_lint::Spot;
use xfmt_repo::{Architecture, Layer, Modules};

use super::{hints::spot_of, mistake::Mistake, settings::globs};

type Entries = Spanned<Vec<Spanned<String>>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(super) struct LayerSettings {
    pub(super) name: Spanned<String>,
    message: Spanned<String>,
    paths: Entries,
    may_import: Option<Entries>,
    never_import: Option<Entries>,
    owns: Option<Entries>,
}

/// The layers of a project, and what to say about them.
#[derive(Default)]
pub(crate) struct Layers {
    pub(crate) architecture: Architecture,
    /// In the same order as in `architecture`.
    pub(crate) notes: Vec<Note>,
    /// Every folder that they name.
    folders: Vec<Folder>,
}

pub(crate) struct Note {
    pub(crate) name: String,
    pub(crate) message: String,
    /// Files that may break it.
    pub(crate) allowed: Vec<Gitignore>,
}

struct Folder {
    written: String,
    globs: Gitignore,
    spot: Spot,
}

impl Layers {
    pub(super) fn read(
        text: &str,
        settings: &[LayerSettings],
        forbids_cycles: bool,
    ) -> Result<Self, Mistake> {
        let mut layers = Self::default();
        layers.architecture.forbids_cycles = forbids_cycles;
        for entry in settings {
            layers.add(text, entry)?;
        }
        Ok(layers)
    }

    fn add(&mut self, text: &str, entry: &LayerSettings) -> Result<(), Mistake> {
        let name = entry.name.get_ref();
        if entry.message.get_ref().trim().is_empty() {
            let message = "Say in `message` what to do instead.".to_owned();
            return Err(Mistake::at(&entry.message, message));
        }
        let LayerSettings {
            may_import,
            never_import,
            owns,
            ..
        } = entry;
        if may_import.is_none() && never_import.is_none() && owns.is_none() {
            let message =
                format!("The layer `{name}` needs `may-import`, `never-import` or `owns`.");
            return Err(Mistake::at(&entry.name, message));
        }
        for (key, list) in [("never-import", never_import), ("owns", owns)] {
            if let Some(list) = list.as_ref().filter(|list| list.get_ref().is_empty()) {
                let message = format!("`{key}` is empty. Delete it, or list something.");
                return Err(Mistake::at(list, message));
            }
        }
        if entry.paths.get_ref().is_empty() {
            let message = format!("The layer `{name}` needs a path, such as `/src/core/`.");
            return Err(Mistake::at(&entry.paths, message));
        }
        for other in may_import.iter().flat_map(|list| list.get_ref()) {
            if !is_folder(other.get_ref()) {
                let message = format!(
                    "`may-import` lists folders of the repository, such as `/src/{}/`. To keep a \
                     package out, use `never-import`.",
                    other.get_ref()
                );
                return Err(Mistake::at(other, message));
            }
        }
        self.architecture.layers.push(Layer {
            paths: globs(entry.paths.get_ref())?,
            allowed: may_import
                .as_ref()
                .map(|list| globs(list.get_ref()))
                .transpose()?,
            never: never_import.as_ref().map(modules).transpose()?,
            owned: owns.as_ref().map(modules).transpose()?,
        });
        self.notes.push(Note {
            name: name.clone(),
            message: entry.message.get_ref().trim().to_owned(),
            allowed: Vec::new(),
        });
        let others = [may_import, never_import, owns].into_iter().flatten();
        let others = others.flat_map(|list| list.get_ref());
        let others = others.filter(|entry| is_folder(entry.get_ref()));
        for entry in entry.paths.get_ref().iter().chain(others) {
            if !entry.get_ref().starts_with('!') {
                self.folders.push(Folder {
                    written: entry.get_ref().clone(),
                    globs: globs(std::slice::from_ref(entry))?,
                    spot: spot_of(text, entry),
                });
            }
        }
        Ok(())
    }

    /// Finds folders that aren't in the repository. `is_there` says whether a pattern matches a
    /// file.
    pub(crate) fn stale(
        &self,
        root: &Path,
        is_there: impl Fn(&Gitignore) -> bool,
    ) -> Vec<(Spot, String)> {
        let is_missing = |folder: &&Folder| {
            let written = folder.written.strip_prefix('/');
            let plain = written.filter(|written| !written.contains(['*', '?', '[', '\\']));
            plain.map_or_else(
                || !is_there(&folder.globs),
                |written| !root.join(written).exists(),
            )
        };
        let stale = self.folders.iter().filter(is_missing);
        stale
            .map(|folder| {
                let message = format!(
                    "`{}` matches no file. Correct or delete it.",
                    folder.written
                );
                (folder.spot, message)
            })
            .collect()
    }
}

/// Whether an entry is a path in the repository and not a package.
fn is_folder(entry: &str) -> bool {
    entry.strip_prefix('!').unwrap_or(entry).starts_with('/')
}

fn modules(entries: &Entries) -> Result<Modules, Mistake> {
    let (folders, packages): (Vec<_>, Vec<_>) = entries
        .get_ref()
        .iter()
        .cloned()
        .partition(|entry| is_folder(entry.get_ref()));
    let packages = packages.iter().map(|entry| {
        let written = entry.get_ref();
        let name = written.strip_prefix('!');
        let is_fine = name.is_some();
        let name = name.unwrap_or(written);
        let is_name = |letter: char| !letter.is_whitespace() && !"*\"'`;,(){}\\".contains(letter);
        if name.is_empty() || name.starts_with('.') || !name.chars().all(is_name) {
            let message = format!(
                "`{written}` isn't a package or a folder. Write a package as the code imports it, \
                 such as `k8s.io/client-go`, and a folder from the root, such as `/src/web/`."
            );
            return Err(Mistake::at(entry, message));
        }
        Ok((name.to_owned(), is_fine))
    });
    Ok(Modules {
        folders: globs(&folders)?,
        packages: packages.collect::<Result<_, _>>()?,
    })
}
