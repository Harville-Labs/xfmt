//! Which file imports which, across languages.

use std::collections::HashSet;

use xfmt_lint::{Link, LinkKind, Links, Moment, Spot, name_hash};

use super::{Modules, below, covers, crates::Crates, go::Packages};
use crate::{
    imports::{Destination, Imports},
    parallel::{Work, in_parallel},
    python::is_python,
    tree::{Target, Tree, join, parent},
};

const INDEX: &[&str] = &[
    "/src/index.ts",
    "/src/index.tsx",
    "/src/index.js",
    "/index.ts",
    "/index.tsx",
    "/index.js",
    "/src/lib/index.ts",
    "/src/lib/index.js",
];
const MOST_HOPS: usize = 16;

/// Where an import leads.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Goal {
    File(usize),
    /// A Go package, by its number.
    Package(usize),
    /// A path in the repository whose imports are not known or don't matter.
    Place(String),
    Outside,
}

/// One import, or one name of it.
pub(super) struct Step<'a> {
    pub(super) spot: Spot,
    pub(super) moment: Moment,
    /// The module as the import writes it.
    pub(super) written: &'a str,
    /// The name that it takes from there.
    name: Option<&'a str>,
    /// Files that only pass the name on.
    pub(super) passed_by: Vec<usize>,
    pub(super) goal: Goal,
}

pub(crate) struct Graph<'a> {
    pub(super) tree: &'a Tree<'a>,
    pub(super) packages: Packages<'a>,
    /// What each file imports.
    pub(super) steps: Vec<Vec<Step<'a>>>,
    root: &'a str,
}

struct Finder<'a, 'b> {
    tree: &'a Tree<'a>,
    imports: &'b Imports<'a>,
    packages: Packages<'a>,
    crates: Crates<'a>,
}

impl<'a> Graph<'a> {
    pub(super) fn new(tree: &'a Tree<'a>, imports: &Imports<'a>, root: &'a str) -> Self {
        let finder = Finder {
            tree,
            imports,
            packages: Packages::new(tree, root),
            crates: Crates::new(tree),
        };
        let steps = in_parallel(tree.files.len(), Work::Looks, |range| {
            let steps = range.map(|file| finder.steps(file));
            steps.collect::<Vec<_>>()
        });
        Self {
            tree,
            packages: finder.packages,
            steps: steps.into_iter().flatten().collect(),
            root,
        }
    }

    /// The path of a file from the root of the repository.
    pub(super) fn path(&self, file: usize) -> &'a str {
        self.below_root(&self.tree.files[file].path)
    }

    fn below_root<'b>(&self, path: &'b str) -> &'b str {
        below(self.root, path)
    }

    pub(super) fn is_checked(&self, file: usize) -> bool {
        self.tree.files[file].is_checked
    }

    /// Whether a file is a module that runs when another one imports it.
    pub(super) fn is_run(&self, file: usize) -> bool {
        let is_script = !matches!(self.tree.summary(file).language, "Go" | "Rust");
        let only_types = [".d.ts", ".d.mts", ".d.cts", ".pyi"];
        is_script && !only_types.iter().any(|end| self.path(file).ends_with(end))
    }

    /// The files whose code an import can run.
    pub(super) fn files_of<'b>(&'b self, goal: &'b Goal) -> &'b [usize] {
        match goal {
            Goal::File(file) => std::slice::from_ref(file),
            Goal::Package(package) => &self.packages.list[*package].1,
            Goal::Place(_) | Goal::Outside => &[],
        }
    }

    pub(super) fn goal_path(&self, goal: &'a Goal) -> Option<&str> {
        match goal {
            Goal::File(file) => Some(self.path(*file)),
            Goal::Package(package) => Some(self.below_root(self.packages.list[*package].0)),
            Goal::Place(path) => Some(self.below_root(path)),
            Goal::Outside => None,
        }
    }

    /// Whether some paths cover what an import leads to.
    pub(super) fn is_among(&self, globs: &ignore::gitignore::Gitignore, goal: &Goal) -> bool {
        let is_folder = |path: &str| {
            let path = self.below_root(path);
            globs.matched_path_or_any_parents(path, true).is_ignore()
        };
        let mut files = self.files_of(goal).iter();
        files.any(|&file| covers(globs, self.path(file)))
            || match goal {
                Goal::Package(package) => is_folder(self.packages.list[*package].0),
                Goal::Place(path) => is_folder(path) || covers(globs, self.below_root(path)),
                Goal::File(_) | Goal::Outside => false,
            }
    }

    /// Whether an import brings in one of some modules.
    pub(super) fn holds(&self, modules: &Modules, file: usize, step: &Step) -> bool {
        let mut passed_by = step.passed_by.iter();
        if self.is_among(&modules.folders, &step.goal)
            || passed_by.any(|&file| covers(&modules.folders, self.path(file)))
        {
            return true;
        }
        if modules.packages.is_empty() || step.written.starts_with('.') {
            return false;
        }
        let is_python = is_python(&self.tree.files[file].path);
        match step.name.filter(|_| is_python) {
            Some(name) => modules.hold_package(&format!("{}.{name}", step.written), true),
            None => modules.hold_package(step.written, is_python),
        }
    }

    /// What to call the end of an import in a message.
    pub(super) fn name(&self, step: &'a Step) -> &str {
        self.goal_path(&step.goal).unwrap_or(step.written)
    }
}

impl<'a> Finder<'a, '_> {
    fn links(&self, file: usize) -> &'a Links {
        let summary = self.tree.summary(file);
        if matches!(summary.language, "Go" | "Rust") {
            &summary.imports
        } else {
            &summary.links
        }
    }

    fn steps(&self, file: usize) -> Vec<Step<'a>> {
        let language = self.tree.summary(file).language;
        let links = self.links(file);
        let mut steps = Vec::new();
        for link in links
            .links
            .iter()
            .filter(|link| link.kind != LinkKind::Mention)
        {
            let written = links.from(link);
            let known = steps.len();
            let mut add = |name, passed_by, goal| {
                let own = Goal::File(file);
                let is_new = steps[known..].iter().all(|step: &Step| step.goal != goal);
                if goal != own && (is_new || goal == Goal::Outside) {
                    steps.push(Step {
                        spot: link.spot,
                        moment: link.moment,
                        written,
                        name,
                        passed_by,
                        goal,
                    });
                }
            };
            match language {
                "Go" => add(None, Vec::new(), self.follow_go(written)),
                "Rust" => {
                    let (passed_by, goal) = self.follow_rust(file, written);
                    add(None, passed_by, goal);
                }
                _ => {
                    let wanted = links.wanted(link);
                    if wanted.is_empty() || link.kind != LinkKind::Names {
                        let (passed_by, goal) = self.follow(file, link, links, None);
                        add(None, passed_by, goal);
                    }
                    for want in wanted.iter().filter(|_| link.kind == LinkKind::Names) {
                        let name = links.wanted_name(want);
                        let (passed_by, goal) = self.follow(file, link, links, Some(name));
                        add(Some(name), passed_by, goal);
                    }
                }
            }
        }
        steps
    }

    fn follow_go(&self, written: &str) -> Goal {
        let Some(folder) = self.packages.folder(written) else {
            return Goal::Outside;
        };
        let package = self.packages.get(&folder);
        package.map_or(Goal::Place(folder), Goal::Package)
    }

    fn follow_rust(&self, file: usize, written: &str) -> (Vec<usize>, Goal) {
        let mut path: Vec<&str> = written.split("::").collect();
        let mut passed_by = Vec::new();
        let mut at = file;
        loop {
            let Some(found) = self.crates.follow(at, &path) else {
                let goal = passed_by.pop().map_or(Goal::Outside, Goal::File);
                return (passed_by, goal);
            };
            let rest = path.split_off(found.used.min(path.len()));
            let next = rest.first().and_then(|name| {
                let links = self.links(found.file);
                let link = asks_for(links, name_hash(name.as_bytes()))?;
                Some(links.from(link))
            });
            let is_known = passed_by.contains(&found.file) || passed_by.len() > MOST_HOPS;
            let Some(next) = next.filter(|_| !is_known) else {
                let place = || Goal::Place(self.tree.files[found.file].path.clone());
                let is_item = found.is_root && !rest.is_empty();
                let goal = if is_item {
                    place()
                } else {
                    Goal::File(found.file)
                };
                return (passed_by, goal);
            };
            passed_by.push(found.file);
            at = found.file;
            path = next.split("::").chain(rest.into_iter().skip(1)).collect();
        }
    }

    /// Finds where a name comes from, or a whole module.
    fn follow(
        &self,
        file: usize,
        link: &Link,
        links: &Links,
        name: Option<&str>,
    ) -> (Vec<usize>, Goal) {
        let from = links.from(link);
        let path = &self.tree.files[file].path;
        let is_python = is_python(path);
        let goal = match self.imports.destination(file, from) {
            Destination::File(target) => {
                return match name.filter(|name| is_python || !is_default(link, links, name)) {
                    Some(name) => self.trace(target, name),
                    None => (Vec::new(), Goal::File(target)),
                };
            }
            Destination::Folder(folder) => {
                let inner = name.map(|name| join(&folder, name));
                let module = inner.as_deref().and_then(|path| self.python_file(path));
                module.map_or(Goal::Place(inner.unwrap_or(folder)), Goal::File)
            }
            _ if from.starts_with('.') => {
                Goal::Place(self.imports.expected_path(file, from, is_python))
            }
            _ if is_python => Goal::Outside,
            _ => self.workspace(from),
        };
        (Vec::new(), goal)
    }

    fn python_file(&self, path: &str) -> Option<usize> {
        match self.tree.find(path, &["/__init__.py", ".py"]) {
            Target::File(file) => Some(file),
            Target::Missing => None,
        }
    }

    /// Follows a name through the files that only pass it on.
    fn trace(&self, start: usize, name: &str) -> (Vec<usize>, Goal) {
        let hash = name_hash(name.as_bytes());
        let mut seen = HashSet::from([start]);
        let mut passed_by = Vec::new();
        let mut file = start;
        while passed_by.len() < MOST_HOPS {
            let links = self.links(file);
            let next = asks_for(links, hash).or_else(|| {
                let mut links = links.links.iter();
                links.find(|link| {
                    let target = self.target(file, link);
                    link.kind == LinkKind::Everything
                        && target.is_some_and(|target| self.has_own(target, hash))
                })
            });
            let next = next.and_then(|link| self.target(file, link));
            let Some(next) = next.filter(|&next| seen.insert(next)) else {
                break;
            };
            passed_by.push(file);
            file = next;
        }
        let path = &self.tree.files[file].path;
        if path.ends_with("/__init__.py")
            && let Some(module) = self.python_file(&join(parent(path), name))
        {
            file = module;
        }
        (passed_by, Goal::File(file))
    }

    fn target(&self, file: usize, link: &Link) -> Option<usize> {
        match self.imports.destination(file, self.links(file).from(link)) {
            Destination::File(target) => Some(target),
            _ => None,
        }
    }

    fn has_own(&self, file: usize, name: u32) -> bool {
        self.links(file).exports.binary_search(&name).is_ok()
    }

    /// Follows an import of another package in the same repository.
    fn workspace(&self, from: &str) -> Goal {
        let manifests = self.imports.manifests;
        let Some((folder, below)) = manifests.folder_of(from) else {
            return Goal::Outside;
        };
        let named = manifests
            .file_of(from)
            .and_then(|path| self.tree.get(&path));
        let index = || match self.tree.find(folder, INDEX) {
            Target::File(file) if below.is_empty() => Some(file),
            _ => None,
        };
        let place = || Goal::Place(join(folder, below));
        named.or_else(index).map_or_else(place, Goal::File)
    }
}

/// The import with which a file gets a name from elsewhere.
fn asks_for(links: &Links, name: u32) -> Option<&Link> {
    links.links.iter().find(|link| {
        let mut wanted = links.wanted(link).iter();
        link.kind == LinkKind::Names && wanted.any(|want| want.name == name)
    })
}

/// Whether a name is the one that a script gives to a default export.
fn is_default(link: &Link, links: &Links, name: &str) -> bool {
    let default = name_hash(b"default");
    let mut wanted = links.wanted(link).iter();
    wanted.any(|want| want.name == default && links.wanted_name(want) == name)
}
