use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

const PROJECT_MARKERS: &[&str] = &["pyproject.toml", ".git"];

/// What the folders around a file say about its imports. Answers are kept, since a run asks about
/// the same folders and modules again and again.
#[derive(Default)]
pub(crate) struct Project {
    /// The folder that paths start from.
    pub(crate) base: PathBuf,
    folder: Folder,
    current: PathBuf,
    folders: HashMap<PathBuf, Folder>,
    roots: HashMap<PathBuf, Root>,
}

/// The modules that a project's root and `src` folders hold.
struct Root {
    top_level: HashSet<String>,
    is_owned: HashMap<String, bool>,
}

#[derive(Default, Clone)]
struct Folder {
    /// Where the project starts.
    root: PathBuf,
    /// The outermost package that the folder belongs to.
    package: Option<PathBuf>,
}

impl Project {
    /// Whether a Python module belongs to the project that holds the file, rather than to a
    /// dependency. It does if it is the file's own package, or lies in the project's root or `src`.
    pub(crate) fn owns_module(&mut self, file: &Path, module: &str) -> bool {
        self.enter(file.parent().unwrap_or(Path::new("")));
        let base = module.split('.').next().unwrap_or_default();
        let package = self.folder.package.as_ref();
        if package.is_some_and(|package| package.ends_with(base)) {
            return true;
        }
        let folders = [self.folder.root.clone(), self.folder.root.join("src")];
        if !self.roots.contains_key(&folders[0]) {
            let root = Root {
                top_level: folders
                    .iter()
                    .flat_map(|folder| modules_in(folder))
                    .collect(),
                is_owned: HashMap::new(),
            };
            self.roots.insert(folders[0].clone(), root);
        }
        let Some(root) = self.roots.get_mut(&folders[0]) else {
            return false;
        };
        if !root.top_level.contains(base) {
            return false;
        }
        if let Some(&is_owned) = root.is_owned.get(module) {
            return is_owned;
        }
        let relative: PathBuf = module.split('.').collect();
        let is_owned = folders.iter().any(|folder| {
            let path = folder.join(&relative);
            path.is_dir()
                || ["py", "pyi"]
                    .iter()
                    .any(|extension| path.with_extension(extension).is_file())
        });
        root.is_owned.insert(module.to_owned(), is_owned);
        is_owned
    }

    /// Whether the folder of a file is a Python package.
    pub(crate) fn has_package(&mut self, file: &Path) -> bool {
        self.enter(file.parent().unwrap_or(Path::new("")));
        self.folder.package.is_some()
    }

    fn enter(&mut self, folder: &Path) {
        if self.current == folder && !self.folder.root.as_os_str().is_empty() {
            return;
        }
        folder.clone_into(&mut self.current);
        if !self.folders.contains_key(folder) {
            self.folders
                .insert(folder.to_owned(), read(&self.base.join(folder)));
        }
        self.folder = self.folders.get(folder).cloned().unwrap_or_default();
    }
}

fn read(folder: &Path) -> Folder {
    let resolved = fs::canonicalize(folder.join(".")).unwrap_or_else(|_| folder.to_owned());
    let package = resolved
        .ancestors()
        .take_while(|folder| folder.join("__init__.py").is_file())
        .last();
    let root = resolved.ancestors().find(|folder| {
        PROJECT_MARKERS
            .iter()
            .any(|marker| folder.join(marker).exists())
    });
    let beside = package.and_then(Path::parent).unwrap_or(&resolved);
    Folder {
        root: root.unwrap_or(beside).to_owned(),
        package: package.map(Path::to_owned),
    }
}

fn modules_in(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let stem = name.split('.').next().unwrap_or_default();
            Some(stem.to_owned())
        })
        .collect()
}
