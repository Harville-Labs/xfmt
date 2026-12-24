//! Which files and exports the scripts of a repository use.

use std::collections::HashSet;

use crate::{
    hashing::Numbers,
    tree::{Tree, name, parent},
};

/// What the imports of some files use.
#[derive(Default)]
pub(crate) struct Notes<'a> {
    /// Files that another one imports.
    pub(crate) used: Vec<usize>,
    /// Files that something imports as a whole, so that any export can be used.
    pub(crate) opened: Vec<usize>,
    /// Files whose exports are handed on together, so that nothing has to name one.
    pub(crate) whole: Vec<usize>,
    /// Names, with the file that has to offer them.
    pub(crate) wanted: Vec<(usize, u32)>,
    /// Names from a place that nobody can tell.
    pub(crate) loose: Vec<u32>,
    /// The last parts of the imports that lead to such a place.
    pub(crate) loose_files: HashSet<&'a str>,
    /// Paths that lead to every file which starts with them.
    pub(crate) patterns: HashSet<String>,
}

pub(crate) struct Uses<'a> {
    tree: &'a Tree<'a>,
    used: Vec<bool>,
    opened: Vec<bool>,
    whole: Vec<bool>,
    wanted: HashSet<(usize, u32)>,
    loose: Numbers,
    loose_files: HashSet<&'a str>,
    patterns: HashSet<String>,
}

impl<'a> Uses<'a> {
    /// Puts notes together. `passed_on` returns the files whose exports a file offers as its own.
    pub(crate) fn new(
        tree: &'a Tree<'a>,
        notes: Vec<Notes<'a>>,
        passed_on: impl Fn(usize) -> Vec<usize>,
    ) -> Self {
        let mut uses = Self {
            tree,
            used: vec![false; tree.files.len()],
            opened: vec![false; tree.files.len()],
            whole: vec![false; tree.files.len()],
            wanted: HashSet::new(),
            loose: Numbers::default(),
            loose_files: HashSet::new(),
            patterns: HashSet::new(),
        };
        let mut wanted = Vec::new();
        let mut whole = Vec::new();
        let mut opened = Vec::new();
        for noted in notes {
            for &file in &noted.opened {
                uses.used[file] = true;
            }
            opened.extend(noted.opened);
            for file in noted.used {
                uses.used[file] = true;
            }
            uses.loose.extend(noted.loose);
            uses.loose_files.extend(noted.loose_files);
            uses.patterns.extend(noted.patterns);
            wanted.extend(noted.wanted);
            whole.extend(noted.whole);
        }
        for (mut waiting, reached) in [(opened, &mut uses.opened), (whole, &mut uses.whole)] {
            while let Some(file) = waiting.pop() {
                if !std::mem::replace(&mut reached[file], true) {
                    waiting.extend(passed_on(file));
                }
            }
        }
        let mut passing = vec![None; tree.files.len()];
        while let Some((file, name)) = wanted.pop() {
            if uses.wanted.insert((file, name)) {
                let next = passing[file].get_or_insert_with(|| passed_on(file));
                wanted.extend(next.iter().map(|&next| (next, name)));
            }
        }
        uses
    }

    /// Whether any script leads to a file.
    pub(crate) fn has_file(&self, file: usize) -> bool {
        let path = &self.tree.files[file].path;
        self.used[file] || self.patterns.iter().any(|start| path.starts_with(start))
    }

    /// Whether some script hands on all exports of a file without naming them.
    pub(crate) fn has_whole(&self, file: usize) -> bool {
        self.whole[file]
    }

    /// Whether some script can use an export, going by all of their imports.
    pub(crate) fn has_export(&self, file: usize, export: u32) -> bool {
        let path = &self.tree.files[file].path;
        self.opened[file]
            || self.wanted.contains(&(file, export))
            || self.loose.contains(&export)
            || self.loose_files.contains(stem(path))
            || self.loose_files.contains(stem(parent(path)))
            || self.patterns.iter().any(|start| path.starts_with(start))
    }
}

/// The last part of a path or an import without its extension.
pub(crate) fn stem(path: &str) -> &str {
    name(path).split('.').next().unwrap_or_default()
}
