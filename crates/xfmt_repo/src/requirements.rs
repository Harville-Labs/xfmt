//! What a Python project says that it depends on.

use std::{collections::HashSet, fs, sync::Arc};

use crate::{
    cache::Cache,
    tree::{Tree, ancestors},
};

/// Packages whose modules have another name.
const RENAMED: &[(&str, &[&str])] = &[
    ("attr", &["attrs"]),
    ("bs4", &["beautifulsoup4"]),
    ("corsheaders", &["django-cors-headers"]),
    ("crypto", &["pycryptodome", "pycrypto"]),
    ("cryptodome", &["pycryptodomex"]),
    (
        "cv2",
        &[
            "opencv-python",
            "opencv-python-headless",
            "opencv-contrib-python",
        ],
    ),
    ("dns", &["dnspython"]),
    ("fitz", &["pymupdf"]),
    ("gi", &["pygobject"]),
    ("git", &["gitpython"]),
    ("mpl-toolkits", &["matplotlib"]),
    ("mysqldb", &["mysqlclient"]),
    ("nacl", &["pynacl"]),
    ("osgeo", &["gdal"]),
    ("pil", &["pillow"]),
    ("pylab", &["matplotlib"]),
    ("pynvml", &["nvidia-ml-py"]),
    ("pytest", &["pytest"]),
    ("rest-framework", &["djangorestframework"]),
    ("skimage", &["scikit-image"]),
    ("sklearn", &["scikit-learn"]),
    ("socks", &["pysocks"]),
    ("usb", &["pyusb"]),
    ("win32api", &["pywin32"]),
    ("win32con", &["pywin32"]),
    ("win32gui", &["pywin32"]),
    ("pythoncom", &["pywin32"]),
    ("wx", &["wxpython"]),
    ("yaml", &["pyyaml", "ruamel-yaml"]),
    ("zmq", &["pyzmq"]),
];
/// Modules that come with Python's installer, or with the program that runs the file.
const PROVIDED: &[&str] = &[
    "__future__",
    "__main__",
    "_pytest",
    "_typeshed",
    "bmesh",
    "bpy",
    "gdb",
    "hou",
    "idaapi",
    "js",
    "lldb",
    "mathutils",
    "maya",
    "pip",
    "pkg_resources",
    "pyodide",
    "setuptools",
    "sublime",
    "sublime_plugin",
    "unreal",
    "vim",
    "wheel",
];
/// The shortest name that can stand for a longer one which contains it.
const SHORTEST_PART: usize = 4;

/// The packages that the files in a folder name.
#[derive(Default)]
struct Listing {
    /// Every word in the files that list what a project depends on, or `None` without such a file.
    declared: Option<HashSet<String>>,
    /// What a lock file adds, which are the packages that those need. Python installs them all in
    /// one place, so that every import can reach them.
    locked: HashSet<String>,
}

impl Listing {
    fn names(&self, module: &str) -> bool {
        let module = normal(module);
        let squashed = module.replace('-', "");
        let renamed = RENAMED.iter().find(|(name, _)| *name == module);
        let renamed = renamed.map_or(&[][..], |(_, packages)| packages);
        let declared = self.declared.iter().flatten();
        let mut all = declared.clone().chain(&self.locked);
        let is_named = all.any(|package| {
            *package == module
                || renamed.contains(&package.as_str())
                || package.replace('-', "") == squashed
                || package.strip_prefix("py") == Some(&module)
        });
        is_named
            || declared.clone().any(|package| {
                package.split('-').any(|part| part == module)
                    || shortens(&module, package)
                    || (squashed.len() >= SHORTEST_PART
                        && package.replace('-', "").contains(&squashed))
            })
    }
}

pub(crate) struct Requirements<'a> {
    tree: &'a Tree<'a>,
    listed: Cache<Arc<Listing>>,
    /// Whether a project lacks a module, by its folder and the module.
    lacking: Cache<bool>,
}

impl<'a> Requirements<'a> {
    pub(crate) fn new(tree: &'a Tree<'a>) -> Self {
        Self {
            tree,
            listed: Cache::default(),
            lacking: Cache::default(),
        }
    }

    /// Whether a project around the file lists what it depends on, without this module.
    pub(crate) fn lack(&self, file: &str, module: &str) -> bool {
        if PROVIDED.contains(&module) {
            return false;
        }
        let listing = ancestors(file).find(|folder| {
            let has_list = |listing: &Listing| listing.declared.is_some();
            self.ask(folder, has_list)
        });
        let Some(project) = listing else {
            return false;
        };
        self.lacking.get(&format!("{project}\n{module}"), || {
            let inside = format!("{project}/");
            let mut below = self
                .tree
                .folders()
                .filter(|folder| folder.starts_with(&inside));
            !self.name(&inside, module) && !below.any(|folder| self.folder_names(folder, module))
        })
    }

    /// Whether a project around the file depends on something that can hold the module.
    pub(crate) fn name(&self, file: &str, module: &str) -> bool {
        ancestors(file).any(|folder| self.folder_names(folder, module))
    }

    fn folder_names(&self, folder: &str, module: &str) -> bool {
        self.ask(folder, |listing| listing.names(module))
    }

    fn ask(&self, folder: &str, question: impl Fn(&Listing) -> bool) -> bool {
        let read = || Arc::new(self.read(folder));
        question(&self.listed.get(folder, read))
    }

    fn read(&self, folder: &str) -> Listing {
        let requirements = format!("{folder}/requirements");
        let mut listing = Listing::default();
        for (folder, is_inside) in [(folder, false), (&requirements, true)] {
            for name in self.tree.entries(folder).iter() {
                let is_lock = name.ends_with(".lock") || name.starts_with("pylock.");
                let is_list = (is_inside && name.ends_with(".txt")) || lists_packages(name);
                if !is_lock && !is_list {
                    continue;
                }
                let text = fs::read_to_string(format!("{folder}/{name}")).unwrap_or_default();
                if is_lock {
                    let lines = text.lines();
                    let names = lines.filter_map(|line| line.trim().strip_prefix("name = \""));
                    listing.locked.extend(names.flat_map(names_in));
                } else if name != "pyproject.toml" || text.contains("dependencies") {
                    let words = listing.declared.get_or_insert_default();
                    words.extend(names_in(&text));
                }
            }
        }
        listing
    }
}

fn lists_packages(name: &str) -> bool {
    matches!(
        name,
        "pyproject.toml"
            | "setup.py"
            | "setup.cfg"
            | "Pipfile"
            | "environment.yml"
            | "environment.yaml"
    ) || (name.contains("requirements") && (name.ends_with(".txt") || name.ends_with(".in")))
}

fn names_in(text: &str) -> impl Iterator<Item = String> {
    text.split(|letter: char| !(letter.is_ascii_alphanumeric() || "._-".contains(letter)))
        .filter(|word| word.starts_with(|first: char| first.is_ascii_alphabetic()))
        .map(normal)
}

/// Whether each part of a name starts the same part of another, as in `grpc` and `grpcio`.
fn shortens(name: &str, package: &str) -> bool {
    let parts = name.split('-').zip(package.split('-'));
    name.contains('-')
        && name.split('-').count() == package.split('-').count()
        && parts.clone().all(|(short, long)| long.starts_with(short))
}

/// Names that only differ in case and in these signs mean the same package.
fn normal(name: &str) -> String {
    name.to_ascii_lowercase().replace(['_', '.'], "-")
}

/// Whether a script lists its own packages in a comment at its top.
pub(crate) fn has_inline_metadata(source: &[u8]) -> bool {
    memchr::memmem::find(source, b"# /// script").is_some()
}

/// Whether others can install the package that a file belongs to.
pub(crate) fn is_library(tree: &Tree, file: &str) -> bool {
    ancestors(file).any(|folder| {
        let entries = tree.entries(folder);
        let has = |name: &str| entries.iter().any(|entry| entry == name);
        has("setup.py")
            || (has("pyproject.toml")
                && fs::read_to_string(format!("{folder}/pyproject.toml"))
                    .is_ok_and(|text| text.contains("[build-system]")))
    })
}
