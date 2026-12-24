//! Finds the mistakes that only show when a repository's files are compared with each other.

mod cache;
mod cargo;
mod conventions;
mod copies;
mod dead;
mod design;
mod dropped;
mod fields;
mod hashing;
mod imports;
mod layers;
mod manifest;
mod parallel;
mod python;
mod requirements;
mod script;
mod terraform;
mod tree;
mod uses;
mod versions;

use std::path::PathBuf;

use xfmt_lint::{Definition, Rule, Spot, Summary};

pub use crate::{
    cache::Cache,
    design::{DesignSettings, Styles},
    layers::{Architecture, Breach, Layer, Modules},
    manifest::read_json,
    parallel::{Work, in_parallel},
};
use crate::{
    dead::Repository, design::Design, imports::Imports, manifest::Manifests, parallel::beside,
    tree::Tree,
};

/// A file of the repository and what is in it.
#[derive(Debug, Clone)]
pub struct Known {
    /// Where it is from the root of the disk, with `/` between the folders.
    pub path: String,
    /// The path to print.
    pub shown: PathBuf,
    pub summary: Summary,
    /// Whether to report what is wrong in this file.
    pub is_checked: bool,
    /// Whether the summary says what is in the file. Without it, only its language is known.
    pub is_read: bool,
}

/// How much of a repository a run is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// Some of its files, so that others can use what is in them.
    Part,
    /// A folder that nothing marks as a repository, so that code elsewhere can use its public names.
    Folder,
    /// All of it.
    Repository,
}

/// Something wrong in one of the files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Which of the files it is in.
    pub file: usize,
    pub spot: Spot,
    pub rule: Rule,
    /// The name or the package that it is about, if there is one.
    pub subject: String,
    pub message: String,
}

/// Names to look for, and files by their names without an extension.
#[derive(Debug, Clone, Default)]
pub struct Search {
    pub names: Vec<String>,
    pub files: Vec<String>,
}

/// What a check has to ask about the repository around the files.
pub struct Surroundings<'a> {
    /// Whether Git ignores a path, so that a build may put a file there. The second argument says
    /// that there are files in the same folder which it doesn't ignore.
    pub is_ignored: &'a (dyn Fn(&str, bool) -> bool + Sync),
    /// Removes what is mentioned by files without a summary.
    pub narrow: &'a (dyn Fn(&mut Search) + Sync),
    pub view: View,
    pub styles: &'a Styles,
    /// The root of the repository, or nothing if there is none.
    pub root: &'a str,
    pub architecture: &'a Architecture,
}

/// What a check found.
#[derive(Debug, Default)]
pub struct Found {
    pub problems: Vec<Problem>,
    /// Imports that a layer of the project's own doesn't allow.
    pub breaches: Vec<Breach>,
}

impl Surroundings<'_> {
    fn is_generated(&self, path: &str, is_folder_known: bool) -> bool {
        let name = tree::name(path);
        ["_pb2", ".pb", "_version", "generated", ".gen"]
            .iter()
            .any(|part| name.contains(part))
            || (self.is_ignored)(path, is_folder_known)
    }
}

/// Compares the files, which have to be sorted by their paths.
pub fn check(files: &[Known], surroundings: &Surroundings) -> Found {
    let (mut problems, mut found) = beside(
        || {
            let mut problems = Vec::new();
            copies::check(files, &mut problems);
            problems
        },
        || check_uses(files, surroundings),
    );
    problems.append(&mut found.problems);
    Found { problems, ..found }
}

/// Finds what is imported but missing, and what is there but not used.
fn check_uses(files: &[Known], surroundings: &Surroundings) -> Found {
    let mut problems = Vec::new();
    let tree = Tree::new(files);
    let (modules, manifests) = beside(
        || python::Resolver::new(&tree),
        || manifests(files, surroundings.view),
    );
    let imports = Imports::new(&tree, &manifests, modules, surroundings);
    let compare = || {
        let uses = imports.check(&mut problems);
        let design = Design {
            tree: &tree,
            manifests: &manifests,
            styles: surroundings.styles,
            root: surroundings.root,
        };
        design.check(&mut problems);
        if surroundings.view == View::Part {
            return;
        }
        let repository = Repository {
            tree: &tree,
            manifests: &manifests,
            uses: &uses,
            surroundings,
        };
        repository.check(&mut problems);
        if surroundings.view == View::Repository {
            versions::check(&repository, &mut problems);
        }
        fields::check(&tree, surroundings.narrow, &mut problems);
    };
    let (mut dropped, ()) = beside(|| dropped::check(&tree), compare);
    problems.append(&mut dropped);
    problems.append(&mut terraform::check(&tree));
    let architecture = surroundings.architecture;
    let breaches = layers::check(
        &tree,
        &imports,
        architecture,
        surroundings.root,
        &mut problems,
    );
    Found { problems, breaches }
}

/// The files whose contents a check on a part of a repository needs, and that weren't read. After
/// they are read, it can need others.
pub fn unread(files: &[Known], surroundings: &Surroundings) -> Vec<usize> {
    let tree = Tree::new(files);
    let manifests = manifests(files, surroundings.view);
    let modules = python::Resolver::new(&tree);
    let imports = Imports::new(&tree, &manifests, modules, surroundings);
    let mut unread = imports.unread();
    let architecture = surroundings.architecture;
    unread.extend(layers::unread(
        &tree,
        &imports,
        architecture,
        surroundings.root,
    ));
    unread.extend(dropped::unread(&tree));
    unread.extend(terraform::unread(&tree));
    unread.sort_unstable();
    unread.dedup();
    unread
}

fn manifests(files: &[Known], view: View) -> Manifests {
    let scripts = || {
        let others = files.iter().filter(|file| file.summary.language != "Rust");
        others.filter(|file| !python::is_python(&file.path))
    };
    let has_imports = scripts().any(|file| !file.summary.links.links.is_empty());
    let linked = scripts().filter(|file| {
        let links = &file.summary.links;
        let asks_who_uses = |definition: &Definition| {
            has_imports
                || file.summary.language != "Go"
                || (definition.is_public && view == View::Repository)
        };
        !links.links.is_empty()
            || !file.summary.versions.is_empty()
            || links.unused.iter().any(asks_who_uses)
    });
    Manifests::around_all(linked.map(|file| file.path.as_str()))
}
