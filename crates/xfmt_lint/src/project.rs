use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use memchr::memmem;

const SCRIPT_KEY: &[u8] = b"\n# requires-python";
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
    /// The oldest Python that each project runs on.
    versions: HashMap<PathBuf, Option<u32>>,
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

    /// The oldest minor version of Python 3 that the project of a file runs on, if it says so.
    pub(crate) fn oldest_python(&mut self, file: &Path) -> Option<u32> {
        self.enter(file.parent().unwrap_or(Path::new("")));
        let root = &self.folder.root;
        if let Some(&known) = self.versions.get(root) {
            return known;
        }
        let settings = fs::read_to_string(root.join("pyproject.toml")).unwrap_or_default();
        let oldest = settings.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            matches!(key.trim(), "requires-python" | "python")
                .then(|| oldest_allowed(value))
                .flatten()
        });
        self.versions.insert(root.clone(), oldest);
        oldest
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

/// The oldest Python that a script names in its own metadata.
pub(crate) fn oldest_for_script(source: &[u8]) -> Option<u32> {
    let at = memmem::find(source, SCRIPT_KEY)? + SCRIPT_KEY.len();
    let line = source[at..].split(|&byte| byte == b'\n').next()?;
    let (_, value) = std::str::from_utf8(line).ok()?.split_once('=')?;
    oldest_allowed(value)
}

/// The minor version in a text such as `">=3.10,<4"`.
fn oldest_allowed(versions: &str) -> Option<u32> {
    versions.split(',').find_map(|part| {
        let part =
            part.trim_matches(|letter: char| letter.is_whitespace() || "\"'".contains(letter));
        let version = part.trim_start_matches(['>', '=', '~', '^']);
        let minor = version.trim_start().strip_prefix("3.")?;
        let digits = minor
            .split(|letter: char| !letter.is_ascii_digit())
            .next()?;
        digits.parse().ok()
    })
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
