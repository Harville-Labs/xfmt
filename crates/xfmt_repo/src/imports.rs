//! Finds imports of modules, names and packages that don't exist.

use std::collections::{HashMap, HashSet};

use xfmt_lint::{Link, LinkKind, Rule, name_hash};

use crate::{
    Problem, Surroundings,
    manifest::Manifests,
    parallel::{Work, in_parallel},
    python::{self, is_python},
    requirements::has_inline_metadata,
    script,
    source::Sources,
    tree::{Tree, join, name, parent},
    uses::{Notes, Uses, stem},
};

/// Names that Python gives to every module.
const MODULE_NAMES: &[&str] = &[
    "__doc__",
    "__file__",
    "__loader__",
    "__name__",
    "__package__",
    "__path__",
    "__spec__",
];

/// Where the imports of all files lead.
pub(crate) struct Imports<'a> {
    tree: &'a Tree<'a>,
    pub(crate) manifests: &'a Manifests,
    surroundings: &'a Surroundings<'a>,
    scripts: script::Resolver<'a>,
    modules: python::Resolver<'a>,
}

/// What one thread finds.
struct Findings<'a> {
    sources: Sources<'a>,
    notes: Notes<'a>,
    problems: Vec<Problem>,
    /// Where the imports in the folder of the last file lead.
    followed: HashMap<&'a str, Destination>,
    folder: &'a str,
}

#[derive(Clone)]
enum Destination {
    File(usize),
    Folder(String),
    Nothing,
    Undeclared(String),
    Elsewhere,
}

impl From<python::Destination> for Destination {
    fn from(from: python::Destination) -> Self {
        match from {
            python::Destination::File(file) => Self::File(file),
            python::Destination::Folder(folder) => Self::Folder(folder),
            python::Destination::Nothing => Self::Nothing,
            python::Destination::Undeclared(package) => Self::Undeclared(package),
            python::Destination::Elsewhere => Self::Elsewhere,
        }
    }
}

impl From<script::Destination> for Destination {
    fn from(from: script::Destination) -> Self {
        match from {
            script::Destination::File(file) => Self::File(file),
            script::Destination::Nothing => Self::Nothing,
            script::Destination::Undeclared(package) => Self::Undeclared(package),
            script::Destination::Elsewhere => Self::Elsewhere,
        }
    }
}

impl<'a> Imports<'a> {
    pub(crate) fn new(
        tree: &'a Tree<'a>,
        manifests: &'a Manifests,
        surroundings: &'a Surroundings<'a>,
    ) -> Self {
        Self {
            tree,
            manifests,
            surroundings,
            scripts: script::Resolver { tree, manifests },
            modules: python::Resolver::new(tree),
        }
    }

    /// Follows every import, and returns what the scripts use.
    pub(crate) fn check(&self, problems: &mut Vec<Problem>) -> Uses<'a> {
        let files = self.tree.files.len();
        let found = in_parallel(files, Work::Looks, |range| {
            let mut findings = Findings {
                sources: Sources::new(self.tree.files),
                notes: Notes::default(),
                problems: Vec::new(),
                followed: HashMap::new(),
                folder: "",
            };
            for file in range {
                let mut undeclared = HashSet::new();
                for link in &self.tree.summary(file).links.links {
                    self.follow(file, link, &mut undeclared, &mut findings);
                }
            }
            (findings.notes, findings.problems)
        });
        let mut notes = Vec::with_capacity(found.len());
        for (noted, mut found) in found {
            notes.push(noted);
            problems.append(&mut found);
        }
        Uses::new(self.tree, notes, |file| self.passed_on(file))
    }

    /// The files that weren't read, and that the imports of the checked files lead to.
    pub(crate) fn unread(&self) -> Vec<usize> {
        let files = self.tree.files;
        let is_script = |file: usize| {
            let language = files[file].summary.language;
            matches!(language, "TypeScript" | "Svelte" | "Vue")
        };
        let mut found = Vec::new();
        for (file, known) in files.iter().enumerate() {
            let links = known.summary.links.links.iter();
            for link in links.filter(|link| {
                link.kind == LinkKind::Everything
                    || (known.is_checked && link.kind != LinkKind::Mention)
            }) {
                match self.destination(file, known.summary.links.from(link)) {
                    Destination::File(target) => found.push(target),
                    Destination::Undeclared(_) if !is_python(&known.path) => {
                        found.extend((0..files.len()).filter(|&file| is_script(file)));
                    }
                    _ => {}
                }
            }
        }
        found.retain(|&file| !files[file].is_read);
        found.sort_unstable();
        found.dedup();
        found
    }

    fn follow(
        &self,
        file: usize,
        link: &Link,
        undeclared: &mut HashSet<String>,
        findings: &mut Findings<'a>,
    ) {
        let known = &self.tree.files[file];
        let from = known.summary.links.from(link);
        let notes = &mut findings.notes;
        if link.kind == LinkKind::Mention {
            if let Destination::File(target) = self.scripts.follow(&known.path, from).into() {
                notes.opened.push(target);
            } else if let Some((start, _)) = from.split_once('*')
                && !name(&known.path).contains(".config.")
            {
                let starts = self.scripts.start_of(&known.path, start);
                notes.patterns.extend(starts);
            }
            return;
        }
        let is_python = is_python(&known.path);
        let folder = parent(&known.path);
        if findings.folder != folder {
            findings.folder = folder;
            findings.followed.clear();
        }
        let destination = findings.followed.entry(from);
        let destination = destination
            .or_insert_with(|| self.destination(file, from))
            .clone();
        let wanted = known.summary.links.wanted(link);
        if !is_python {
            let names = wanted.iter().map(|want| want.name);
            if let Destination::File(target) = destination {
                if target != file {
                    notes.used.push(target);
                }
                if link.kind == LinkKind::Module {
                    notes.opened.push(target);
                }
                notes.wanted.extend(names.map(|name| (target, name)));
            } else {
                notes.loose_files.insert(stem(from));
                notes.loose.extend(names);
            }
        }
        let is_setup = name(&known.path) == "setup.py";
        if known.is_checked && !link.is_optional && !is_setup {
            self.report(file, link, destination, undeclared, findings);
        }
    }

    fn destination(&self, file: usize, from: &str) -> Destination {
        let path = &self.tree.files[file].path;
        if is_python(path) {
            self.modules.follow(path, from).into()
        } else {
            self.scripts.follow(path, from).into()
        }
    }

    fn report(
        &self,
        file: usize,
        link: &Link,
        destination: Destination,
        undeclared: &mut HashSet<String>,
        findings: &mut Findings<'a>,
    ) {
        let known = &self.tree.files[file];
        let from = known.summary.links.from(link);
        let is_python = is_python(&known.path);
        let sources = &mut findings.sources;
        let mut report = |spot, rule, subject: &str, message| {
            findings.problems.push(Problem {
                file,
                spot,
                rule,
                subject: subject.to_owned(),
                message,
            });
        };
        match destination {
            Destination::Nothing => {
                let path = self.expected_path(file, from, is_python);
                let is_built = is_python && self.modules.has_compiled_modules(&known.path);
                let is_folder_known = self.tree.has_folder(parent(&path));
                if !is_built && !self.surroundings.is_generated(&path, is_folder_known) {
                    let message = format!(
                        "There is no module `{from}`. Import one that exists, or add the file."
                    );
                    report(link.spot, Rule::MissingModule, from, message);
                }
            }
            Destination::Undeclared(package) => {
                let is_known = undeclared.contains(&package)
                    || (is_python && has_inline_metadata(sources.text(file).as_bytes()));
                if !is_known {
                    let list = if is_python {
                        "the project's dependencies"
                    } else {
                        "`package.json`"
                    };
                    let message = format!(
                        "`{package}` isn't in {list}. Check that the package is real, then add it. If \
                         something else installs it, list it in `provided-packages`."
                    );
                    report(link.spot, Rule::UndeclaredPackage, &package, message);
                    undeclared.insert(package);
                }
            }
            Destination::File(target) => {
                for want in known.summary.links.wanted(link) {
                    if self.has(target, want.name)
                        || (is_python && self.modules.has_child(target, want.name))
                    {
                        continue;
                    }
                    let name = sources.name(file, want.spot);
                    if !(is_python && self.is_submodule(target, &name)) {
                        report(want.spot, Rule::MissingExport, &name, missing(from, &name));
                    }
                }
            }
            Destination::Folder(folder) => {
                for want in known.summary.links.wanted(link) {
                    let name = sources.name(file, want.spot);
                    if !self.modules.has_module(&folder, &name) && !is_given(&name) {
                        report(want.spot, Rule::MissingExport, &name, missing(from, &name));
                    }
                }
            }
            Destination::Elsewhere => {}
        }
    }

    /// The files whose exports a file passes on with `export *`.
    fn passed_on(&self, file: usize) -> Vec<usize> {
        let links = &self.tree.summary(file).links;
        let everything = links
            .links
            .iter()
            .filter(|link| link.kind == LinkKind::Everything);
        everything
            .filter_map(|link| match self.destination(file, links.from(link)) {
                Destination::File(next) => Some(next),
                _ => None,
            })
            .collect()
    }

    fn is_submodule(&self, file: usize, name: &str) -> bool {
        let package = self.modules.package(file);
        is_given(name) || package.is_some_and(|package| self.modules.has_module(package, name))
    }

    /// Whether a file exports a name, or could, itself or with `export *`.
    fn has(&self, file: usize, wanted: u32) -> bool {
        if self.offers(file, wanted) {
            return true;
        }
        let mut seen = HashSet::from([file]);
        let mut waiting = vec![file];
        while let Some(file) = waiting.pop() {
            let known = &self.tree.files[file];
            let is_default = !is_python(&known.path) && wanted == name_hash(b"default");
            let links = &known.summary.links;
            let mut chained = links.links.iter();
            let is_found = chained.any(|link| {
                if link.kind != LinkKind::Everything {
                    return false;
                }
                match self.destination(file, links.from(link)) {
                    Destination::File(next) => {
                        let is_new = !is_default && seen.insert(next);
                        if is_new {
                            waiting.push(next);
                        }
                        is_new && self.offers(next, wanted)
                    }
                    _ => true,
                }
            });
            if is_found {
                return true;
            }
        }
        false
    }

    /// Whether a file exports a name itself, or could.
    fn offers(&self, file: usize, wanted: u32) -> bool {
        let known = &self.tree.files[file];
        let links = &known.summary.links;
        let is_untyped = || !is_python(&known.path) && !is_typed(&known.path);
        is_open(&known.path, known.summary.language)
            || links.exports(wanted)
            || (links.exports.is_empty() && is_untyped())
    }

    fn expected_path(&self, file: usize, from: &str, is_python: bool) -> String {
        let folder = parent(&self.tree.files[file].path);
        if !is_python {
            let aliased = self
                .manifests
                .follow_alias(&self.tree.files[file].path, from);
            let path = aliased.into_iter().next();
            return path.unwrap_or_else(|| join(folder, from));
        }
        let rest = from.trim_start_matches('.');
        let above = "../".repeat((from.len() - rest.len()).saturating_sub(1));
        join(&join(folder, &above), &rest.replace('.', "/")) + ".py"
    }
}

fn missing(from: &str, name: &str) -> String {
    format!("`{from}` has no `{name}`. Import a name that it has, or define it there.")
}

fn is_given(name: &str) -> bool {
    MODULE_NAMES.contains(&name)
}

/// Whether a file can offer names that its summary doesn't have.
fn is_open(path: &str, language: &str) -> bool {
    let is_code = matches!(language, "TypeScript" | "Python");
    !is_code
        || [
            ".svelte", ".vue", ".d.ts", ".d.mts", ".d.cts", ".pyi", ".html",
        ]
        .iter()
        .any(|ending| path.ends_with(ending))
}

/// Whether a compiler has already turned down everything but modules here.
fn is_typed(path: &str) -> bool {
    [".ts", ".tsx", ".mts"]
        .iter()
        .any(|ending| name(path).ends_with(ending))
}
