//! Follows the imports of Go files, which lead to folders.

use std::{
    collections::{HashMap, HashSet},
    fs,
};

use crate::tree::{Tree, ancestors, parent};

/// The Go modules and packages of a repository.
pub(super) struct Packages<'a> {
    /// The path of each module, and its folder. The longest path comes first.
    modules: Vec<(String, &'a str)>,
    by_folder: HashMap<&'a str, usize>,
    /// The files of each package that other packages get.
    pub(super) list: Vec<(&'a str, Vec<usize>)>,
}

impl<'a> Packages<'a> {
    pub(super) fn new(tree: &Tree<'a>, root: &str) -> Self {
        let mut packages = Self {
            modules: Vec::new(),
            by_folder: HashMap::new(),
            list: Vec::new(),
        };
        let mut looked = HashSet::new();
        for (index, file) in tree.files.iter().enumerate() {
            if file.summary.language != "Go" {
                continue;
            }
            let own = ancestors(&file.path).take_while(|folder| folder.starts_with(root));
            for folder in own.take_while(|folder| looked.insert(*folder)) {
                let path = module_path(folder).map(|path| (path, folder));
                packages.modules.extend(path);
            }
            if file.path.ends_with("_test.go") {
                continue;
            }
            let folder = parent(&file.path);
            let next = packages.list.len();
            let package = *packages.by_folder.entry(folder).or_insert(next);
            if package == next {
                packages.list.push((folder, Vec::new()));
            }
            packages.list[package].1.push(index);
        }
        let modules = &mut packages.modules;
        modules.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));
        packages
    }

    /// The folder in the repository that an import means.
    pub(super) fn folder(&self, from: &str) -> Option<String> {
        self.modules.iter().find_map(|(path, folder)| {
            let below = from.strip_prefix(path.as_str())?;
            (below.is_empty() || below.starts_with('/')).then(|| format!("{folder}{below}"))
        })
    }

    pub(super) fn get(&self, folder: &str) -> Option<usize> {
        self.by_folder.get(folder).copied()
    }
}

/// The path in the `go.mod` of a folder.
fn module_path(folder: &str) -> Option<String> {
    let text = fs::read_to_string(format!("{folder}/go.mod")).ok()?;
    let mut lines = text.lines();
    let path = lines.find_map(|line| line.trim().strip_prefix("module "))?;
    let path = path.split("//").next().unwrap_or_default();
    Some(path.trim().trim_matches('"').to_owned())
}
