//! Which files there are, and which of them an import can mean.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::Arc,
};

use xfmt_lint::Summary;

use crate::{Known, cache::Cache};

/// The files of a repository by their paths. Paths are texts with `/` between the folders.
pub(crate) struct Tree<'a> {
    pub(crate) files: &'a [Known],
    by_path: HashMap<&'a str, usize>,
    folders: HashSet<&'a str>,
    /// What is in the folders that were looked at on the disk.
    listed: Cache<Arc<[String]>>,
}

/// What a path leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    File(usize),
    Missing,
}

impl<'a> Tree<'a> {
    pub(crate) fn new(files: &'a [Known]) -> Self {
        let mut by_path = HashMap::with_capacity(files.len());
        let mut folders = HashSet::new();
        for (index, file) in files.iter().enumerate() {
            let path = file.path.as_str();
            by_path.insert(path, index);
            let mut folder = parent(path);
            while !folder.is_empty() && folders.insert(folder) {
                folder = parent(folder);
            }
        }
        Self {
            files,
            by_path,
            folders,
            listed: Cache::default(),
        }
    }

    pub(crate) fn summary(&self, file: usize) -> &'a Summary {
        &self.files[file].summary
    }

    pub(crate) fn get(&self, path: &str) -> Option<usize> {
        self.by_path.get(path).copied()
    }

    /// Whether the folder holds a file that was read, at any depth.
    pub(crate) fn has_folder(&self, path: &str) -> bool {
        self.folders.contains(path)
    }

    /// Finds the first of some endings that makes the path a file.
    pub(crate) fn find(&self, path: &str, endings: &[&str]) -> Target {
        let mut candidate = String::with_capacity(path.len() + 16);
        for ending in endings {
            candidate.clear();
            candidate.push_str(path);
            candidate.push_str(ending);
            if let Some(file) = self.get(&candidate) {
                return Target::File(file);
            }
        }
        Target::Missing
    }

    pub(crate) fn folders(&self) -> impl Iterator<Item = &'a str> {
        self.folders.iter().copied()
    }

    /// Whether the folder has something on the disk with this name, followed by something that
    /// `suits`.
    pub(crate) fn may_have(&self, path: &str, suits: impl Fn(&str) -> bool) -> bool {
        let name = name(path);
        let entries = self.entries(parent(path));
        let first = entries.partition_point(|entry| entry.as_str() < name);
        entries[first..]
            .iter()
            .map_while(|entry| entry.strip_prefix(name))
            .any(suits)
    }

    /// The names of what is in a folder on the disk, sorted.
    pub(crate) fn entries(&self, folder: &str) -> Arc<[String]> {
        self.listed.get(folder, || {
            let is_there = self.has_folder(folder) || Path::new(folder).is_dir();
            if is_there { list(folder) } else { Vec::new() }.into()
        })
    }
}

fn list(folder: &str) -> Vec<String> {
    let entries = fs::read_dir(Path::new(folder)).into_iter().flatten();
    let mut names: Vec<_> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort_unstable();
    names
}

/// Whether what follows a name in a folder is nothing or an extension.
pub(crate) fn is_extension(rest: &str) -> bool {
    rest.is_empty() || rest.starts_with('.')
}

pub(crate) fn parent(path: &str) -> &str {
    path.rfind('/').map_or("", |at| &path[..at])
}

pub(crate) fn name(path: &str) -> &str {
    path.rfind('/').map_or(path, |at| &path[at + 1..])
}

/// The folders around a path, from the innermost.
pub(crate) fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(parent(path)), |folder| Some(parent(folder)))
        .take_while(|folder| !folder.is_empty())
}

/// Follows a relative path from a folder.
pub(crate) fn join(folder: &str, relative: &str) -> String {
    let mut path = folder.to_owned();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => path.truncate(parent(&path).len()),
            _ => {
                path.push('/');
                path.push_str(part);
            }
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::{ancestors, join};

    #[test]
    fn relative_paths_are_followed_from_a_folder() {
        assert_eq!(join("/a/b", "./c"), "/a/b/c");
        assert_eq!(join("/a/b", "../c/d.js"), "/a/c/d.js");
        assert_eq!(join("/a/b", ".."), "/a");
        assert_eq!(join("/a", "../../.."), "");
    }

    #[test]
    fn ancestors_start_with_the_folder_of_the_file() {
        assert_eq!(ancestors("/a/b/c.ts").collect::<Vec<_>>(), ["/a/b", "/a"]);
    }
}
