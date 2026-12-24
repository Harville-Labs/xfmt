//! Keeps the parts of a repository apart that its settings say should not import each other.

mod crates;
mod cycles;
mod go;
mod graph;
mod reach;

use ignore::gitignore::Gitignore;
use xfmt_lint::{Moment, Spot};

use self::{
    graph::{Graph, Step},
    reach::Reach,
};
use crate::{Problem, imports::Imports, tree::Tree};

/// What a repository says about its imports.
#[derive(Default)]
pub struct Architecture {
    pub layers: Vec<Layer>,
    /// Whether files may not import each other in a circle.
    pub forbids_cycles: bool,
}

impl Architecture {
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty() && !self.forbids_cycles
    }

    /// Whether a layer with this file also looks at what its imports import.
    fn follows_chains_from(&self, path: &str) -> bool {
        let mut layers = self.layers.iter();
        layers.any(|layer| layer.never.is_some() && covers(&layer.paths, path))
    }
}

/// Some files, and what they may import.
pub struct Layer {
    /// The files, by their paths from the root of the repository.
    pub paths: Gitignore,
    /// The only other folders that these files import.
    pub allowed: Option<Gitignore>,
    /// What these files don't import, not even through others.
    pub never: Option<Modules>,
    /// What only these files import.
    pub owned: Option<Modules>,
}

/// Folders of the repository, and packages from elsewhere.
pub struct Modules {
    pub folders: Gitignore,
    /// Each one as code imports it, and whether that is fine. The last one that fits an import
    /// decides.
    pub packages: Vec<(String, bool)>,
}

impl Modules {
    fn hold_file(&self, path: &str) -> bool {
        covers(&self.folders, path)
    }

    fn hold_package(&self, written: &str, is_python: bool) -> bool {
        let written = written.strip_prefix("node:").unwrap_or(written);
        let fits = |(package, _): &&(String, bool)| {
            let mut written = parts(written, is_python);
            parts(package, is_python).all(|part| written.next() == Some(part))
        };
        let mut packages = self.packages.iter().rev();
        packages.find(fits).is_some_and(|(_, is_fine)| !is_fine)
    }
}

/// The parts of `a/b`, `a::b` or, in Python, `a.b`.
fn parts(module: &str, is_python: bool) -> impl Iterator<Item = &str> {
    let is_separator = move |letter| matches!(letter, '/' | ':') || (is_python && letter == '.');
    module.split(is_separator).filter(|part| !part.is_empty())
}

fn covers(globs: &Gitignore, path: &str) -> bool {
    globs.matched_path_or_any_parents(path, false).is_ignore()
}

/// A path from the root of the repository.
fn below<'a>(root: &str, path: &'a str) -> &'a str {
    let below = path.strip_prefix(root).unwrap_or(path);
    below.trim_start_matches('/')
}

/// An import that a layer doesn't allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Breach {
    pub file: usize,
    pub spot: Spot,
    /// Which of the layers it breaks.
    pub layer: usize,
    /// What it does, as a sentence.
    pub message: String,
}

/// Finds the imports that break the rules about layers, and those that go in a circle.
pub(crate) fn check<'a>(
    tree: &'a Tree<'a>,
    imports: &Imports<'a>,
    architecture: &Architecture,
    root: &'a str,
    problems: &mut Vec<Problem>,
) -> Vec<Breach> {
    if architecture.is_empty() {
        return Vec::new();
    }
    let graph = Graph::new(tree, imports, root);
    if architecture.forbids_cycles {
        cycles::check(&graph, problems);
    }
    let mut breaches = Vec::new();
    for (index, layer) in architecture.layers.iter().enumerate() {
        let border = Border {
            graph: &graph,
            layer,
            index,
        };
        border.check(&mut breaches);
    }
    breaches
}

/// The files that weren't read, and that a chain of imports could go through.
pub(crate) fn unread<'a>(
    tree: &'a Tree<'a>,
    imports: &Imports<'a>,
    architecture: &Architecture,
    root: &'a str,
) -> Vec<usize> {
    let mut checked = tree.files.iter().filter(|file| file.is_checked);
    if !checked.any(|file| architecture.follows_chains_from(below(root, &file.path))) {
        return Vec::new();
    }
    let graph = Graph::new(tree, imports, root);
    let steps = graph.steps.iter().flatten();
    let runs = steps.filter(|step| step.moment != Moment::Never);
    let found = runs.flat_map(|step| graph.files_of(&step.goal).iter().copied());
    found.filter(|&file| !tree.files[file].is_read).collect()
}

/// One layer and the imports around it.
struct Border<'a> {
    graph: &'a Graph<'a>,
    layer: &'a Layer,
    index: usize,
}

impl Border<'_> {
    fn check(&self, breaches: &mut Vec<Breach>) {
        let is_own: Vec<bool> = (0..self.graph.steps.len())
            .map(|file| covers(&self.layer.paths, self.graph.path(file)))
            .collect();
        let never = self.layer.never.as_ref();
        let reach = never.map(|never| Reach::new(self.graph, &is_own, never));
        for (file, steps) in self.graph.steps.iter().enumerate() {
            if !self.graph.is_checked(file) {
                continue;
            }
            let mut last = None;
            for step in steps.iter().filter(|step| step.moment != Moment::Never) {
                let message = if is_own[file] {
                    self.leaves(file, step, reach.as_ref())
                } else {
                    self.enters(file, step)
                };
                if let Some(message) = message.filter(|_| last != Some(step.spot)) {
                    last = Some(step.spot);
                    breaches.push(Breach {
                        file,
                        spot: step.spot,
                        layer: self.index,
                        message,
                    });
                }
            }
        }
    }

    /// Says what is wrong with an import from inside the layer.
    fn leaves(&self, file: usize, step: &Step, reach: Option<&Reach>) -> Option<String> {
        if let (Some(never), Some(reach)) = (&self.layer.never, reach) {
            if self.graph.holds(never, file, step) {
                return Some(format!("This imports `{}`.", self.graph.name(step)));
            }
            if let Some(chain) = reach.chain(step) {
                let (end, between) = chain.split_last()?;
                let between = between.join("`, then `");
                return Some(format!("This leads to `{end}` through `{between}`."));
            }
        }
        let allowed = self.layer.allowed.as_ref()?;
        let path = self.graph.goal_path(&step.goal)?;
        let is_fine = |globs| self.graph.is_among(globs, &step.goal);
        let is_breach = !is_fine(allowed) && !is_fine(&self.layer.paths);
        is_breach.then(|| format!("This imports `{path}`."))
    }

    /// Says what is wrong with an import from outside the layer.
    fn enters(&self, file: usize, step: &Step) -> Option<String> {
        let owned = self.layer.owned.as_ref()?;
        let is_own_file = |modules: &Modules| modules.hold_file(self.graph.path(file));
        let is_breach = self.graph.holds(owned, file, step) && !is_own_file(owned);
        is_breach.then(|| format!("This imports `{}`.", self.graph.name(step)))
    }
}
