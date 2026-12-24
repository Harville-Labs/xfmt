//! Follows the paths in Rust files, such as `crate::a::B`, to the files of their modules.

use std::{collections::HashMap, fs};

use toml::{Table, Value};

use crate::tree::{Target, Tree, ancestors, join, name, parent};

const MODULE_FILES: &[&str] = &[".rs", "/mod.rs"];
const ROOT_FILES: &[&str] = &["/lib.rs", "/main.rs"];

/// The crates of a workspace.
pub(super) struct Crates<'a> {
    tree: &'a Tree<'a>,
    /// The folder with the sources of each crate, by the folder of the crate.
    sources: HashMap<&'a str, String>,
    /// The same by the name that code uses.
    names: HashMap<String, String>,
}

/// Where a path leads.
pub(super) struct Found {
    pub(super) file: usize,
    /// How many parts of the path are the names of modules.
    pub(super) used: usize,
    /// Whether the file is the root of a crate, which knows all of its modules.
    pub(super) is_root: bool,
}

impl<'a> Crates<'a> {
    pub(super) fn new(tree: &'a Tree<'a>) -> Self {
        let mut crates = Self {
            tree,
            sources: HashMap::new(),
            names: HashMap::new(),
        };
        let manifests = tree
            .files
            .iter()
            .filter(|file| name(&file.path) == "Cargo.toml");
        for file in manifests {
            let folder = parent(&file.path);
            let text = fs::read_to_string(&file.path).unwrap_or_default();
            let Ok(manifest) = text.parse::<Table>() else {
                continue;
            };
            let value = |table: &str, key: &str| {
                let table = manifest.get(table)?;
                table.get(key).and_then(Value::as_str)
            };
            let Some(package) = value("package", "name") else {
                continue;
            };
            let library = value("lib", "path").unwrap_or("src/lib.rs");
            let sources = parent(&join(folder, library)).to_owned();
            let name = value("lib", "name").unwrap_or(package).replace('-', "_");
            crates.sources.insert(folder, sources.clone());
            crates.names.insert(name, sources);
        }
        crates
    }

    pub(super) fn follow(&self, file: usize, path: &[&str]) -> Option<Found> {
        let from = self.tree.files[file].path.as_str();
        let mut used = 1;
        let mut module = match *path.first()? {
            "crate" => self.root_of(from),
            "self" => {
                let ups = path[1..].iter().take_while(|part| **part == "super");
                let ups = ups.count();
                used += ups;
                let own = module_of(from);
                (0..ups).fold(own, |module, _| parent(&module).to_owned())
            }
            other => self.names.get(other)?.clone(),
        };
        let mut found = self.file_of(&module, from);
        let mut is_root = found.is_some_and(|file| self.is_root(file));
        while let Some(part) = path.get(used) {
            let next = format!("{module}/{part}");
            let Target::File(file) = self.tree.find(&next, MODULE_FILES) else {
                break;
            };
            found = Some(file);
            is_root = false;
            module = next;
            used += 1;
        }
        Some(Found {
            file: found?,
            used,
            is_root,
        })
    }

    /// The folder of the modules that `crate::` starts from in a file.
    fn root_of(&self, file: &str) -> String {
        let mut around = ancestors(file).filter_map(|folder| self.sources.get(folder));
        let sources = around.next();
        let own = sources.filter(|sources| {
            let below = file.strip_prefix(sources.as_str());
            below.is_some_and(|below| below.starts_with('/') && !below.starts_with("/bin/"))
        });
        own.cloned().unwrap_or_else(|| parent(file).to_owned())
    }

    fn file_of(&self, module: &str, from: &str) -> Option<usize> {
        if parent(from) == module && name(from) == "main.rs" {
            return self.tree.get(from);
        }
        let mut endings = [MODULE_FILES, ROOT_FILES].into_iter();
        endings.find_map(|endings| match self.tree.find(module, endings) {
            Target::File(file) => Some(file),
            Target::Missing => None,
        })
    }

    fn is_root(&self, file: usize) -> bool {
        matches!(name(&self.tree.files[file].path), "lib.rs" | "main.rs")
    }
}

/// The folder for the modules that a file declares.
fn module_of(file: &str) -> String {
    let folder = parent(file);
    match name(file) {
        "lib.rs" | "main.rs" | "mod.rs" => folder.to_owned(),
        name => join(folder, name.strip_suffix(".rs").unwrap_or(name)),
    }
}
