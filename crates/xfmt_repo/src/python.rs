//! Follows the imports of Python files.

use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
};

use xfmt_lint::{is_standard_module, name_hash};

use crate::{
    Known,
    requirements::Requirements,
    tree::{Target, Tree, ancestors, join, name, parent},
};

const ENDINGS: &[&str] = &["/__init__.py", "/__init__.pyi", ".py", ".pyi"];
const COMPILED: &[&str] = &[
    "", ".so", ".pyd", ".pyx", ".pxd", ".py", ".pyi", ".cpython", ".abi3",
];

/// Where an import leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Destination {
    File(usize),
    /// A package without an `__init__.py`.
    Folder(String),
    /// A place in the repository with nothing there.
    Nothing,
    /// A package that the project doesn't depend on.
    Undeclared(String),
    /// Somewhere that nobody can tell from the outside.
    Elsewhere,
}

pub(crate) struct Resolver<'a> {
    tree: &'a Tree<'a>,
    requirements: Requirements<'a>,
    /// The folders that hold a module or a package, by its name.
    homes: HashMap<&'a str, BTreeSet<&'a str>>,
    /// The modules of each package, by the hashes of their names.
    children: HashSet<(&'a str, u32)>,
}

impl<'a> Resolver<'a> {
    pub(crate) fn new(tree: &'a Tree<'a>) -> Self {
        let mut homes: HashMap<&str, BTreeSet<&str>> = HashMap::new();
        let mut seen = HashSet::new();
        let mut children = HashSet::new();
        for file in tree.files {
            if !is_python(&file.path) {
                continue;
            }
            let stem = name(&file.path).split('.').next().unwrap_or_default();
            homes.entry(stem).or_default().insert(parent(&file.path));
            children.insert((parent(&file.path), name_hash(stem.as_bytes())));
            for folder in ancestors(&file.path) {
                if !seen.insert(folder) {
                    break;
                }
                homes
                    .entry(name(folder))
                    .or_default()
                    .insert(parent(folder));
                children.insert((parent(folder), name_hash(name(folder).as_bytes())));
            }
        }
        let has_imports = |file: &&Known| {
            is_python(&file.path) && !file.summary.links.links.is_empty()
        };
        let importing = tree.files.iter().filter(has_imports);
        let mut folders = HashSet::new();
        for file in importing {
            for folder in ancestors(&file.path) {
                if !folders.insert(folder) {
                    break;
                }
            }
        }
        let requirements = Requirements::new(tree, folders);
        requirements.prepare();
        Self {
            tree,
            requirements,
            homes,
            children,
        }
    }

    pub(crate) fn follow(&self, file: &str, module: &str) -> Destination {
        let rest = module.trim_start_matches('.');
        let dots = module.len() - rest.len();
        if dots > 0 {
            let above = "../".repeat(dots - 1);
            return self.at(&join(parent(file), &above), rest);
        }
        let top = rest.split('.').next().unwrap_or_default();
        if is_standard_module(top) || top.is_empty() {
            return Destination::Elsewhere;
        }
        let Some(homes) = self.homes.get(top) else {
            return if self.requirements.lack(file, top) {
                Destination::Undeclared(top.to_owned())
            } else {
                Destination::Elsewhere
            };
        };
        let mut own = Vec::new();
        for folder in ancestors(file) {
            for home in [Cow::Borrowed(folder), format!("{folder}/src").into()] {
                if homes.contains(&*home) {
                    own.push(self.at(&home, rest));
                }
            }
        }
        let is_installable =
            |folder: &str| matches!(self.tree.find(folder, &["/__init__.py"]), Target::File(_));
        let is_certain = own.len() == 1
            && !ancestors(file)
                .filter(|folder| homes.contains(folder))
                .any(is_installable);
        let others = homes.iter().map(|home| self.at(home, rest));
        let found = own
            .into_iter()
            .chain(others)
            .find(|found| *found != Destination::Nothing);
        match found {
            Some(found) if is_certain => found,
            Some(_) => Destination::Elsewhere,
            None if is_certain && !self.requirements.name(file, top) => Destination::Nothing,
            None => Destination::Elsewhere,
        }
    }

    fn at(&self, folder: &str, module: &str) -> Destination {
        let path = join(folder, &module.replace('.', "/"));
        if let Target::File(file) = self.tree.find(&path, ENDINGS) {
            return Destination::File(file);
        }
        if self.tree.has_folder(&path) {
            return Destination::Folder(path);
        }
        let is_inside_a_file =
            || matches!(self.tree.find(parent(&path), &[".py"]), Target::File(_));
        if self.tree.may_have(&path, is_module) || is_inside_a_file() {
            return Destination::Elsewhere;
        }
        Destination::Nothing
    }

    /// Whether a file is a package that has a module with this name.
    pub(crate) fn has_child(&self, file: usize, module: u32) -> bool {
        self.package(file)
            .is_some_and(|package| self.children.contains(&(package, module)))
    }

    /// Whether a package has a module or a package of this name.
    pub(crate) fn has_module(&self, package: &str, module: &str) -> bool {
        self.at(package, module) != Destination::Nothing
    }

    /// Whether a build around the file compiles modules, which nobody can see before.
    pub(crate) fn has_compiled_modules(&self, file: &str) -> bool {
        ancestors(file).any(|folder| {
            let entries = self.tree.entries(folder);
            let has = |names: &[&str]| entries.iter().any(|entry| names.contains(&entry.as_str()));
            has(&["pyproject.toml", "setup.py"])
                && has(&["Cargo.toml", "CMakeLists.txt", "meson.build"])
        })
    }

    pub(crate) fn package(&self, file: usize) -> Option<&'a str> {
        let path = self.tree.files[file].path.as_str();
        name(path).starts_with("__init__.").then(|| parent(path))
    }
}

/// Whether what follows a name in a folder makes it something that Python can import.
fn is_module(rest: &str) -> bool {
    COMPILED
        .iter()
        .any(|ending| rest == *ending || (!ending.is_empty() && rest.starts_with(ending)))
}

pub(crate) fn is_python(path: &str) -> bool {
    let extension = Path::new(path).extension();
    extension.is_some_and(|extension| extension == "py" || extension == "pyi")
}
