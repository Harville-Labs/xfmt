//! Finds calls that drop an error which the repository's own Go code returns.

use std::{
    collections::{HashMap, HashSet},
    fs,
    hash::{BuildHasherDefault, Hash},
};

use xfmt_lint::{Callable, Dropped, Holder, Rule, name_hash};

use crate::{
    Problem,
    hashing::{Numbers, Spread},
    parallel::{Work, in_parallel},
    tree::{Tree, ancestors, parent},
};

const DROPPED: &str = "This returns an error that nothing checks, so nobody learns of a failure. Check it: `if err := ...; err != nil { return err }`. If it really doesn't matter, write `_ =` before it.";
const WAITING: &str = "This returns an error, which `go` and `defer` drop, so nobody learns of a failure. Call it in a function that handles the error: `defer func() { if err := ...; err != nil { ... } }()`.";

/// The folder of a package, the type if it is a method, and the name.
type Key = (u32, Option<u32>, u32);

/// What all functions with some name have in common. Files for different systems can each have one.
#[derive(Clone, Copy)]
struct Outcome {
    all_return_error: bool,
    any_may_fail: bool,
}

type Outcomes<T> = HashMap<T, Outcome, BuildHasherDefault<Spread>>;

#[derive(Default)]
struct Callables {
    exact: Outcomes<Key>,
    /// Methods of any type, by their folder.
    methods: Outcomes<(u32, u32)>,
    /// Folders with files that weren't read, which may declare something else.
    unsure: Numbers,
}

impl Callables {
    fn new(tree: &Tree, wanted: &Numbers) -> Self {
        let mut callables = Self::default();
        for file in tree
            .files
            .iter()
            .filter(|file| is_go(file.summary.language))
        {
            let folder = folder_hash(&file.path);
            if !file.is_read {
                callables.unsure.insert(folder);
            }
            let declared = file.summary.results.callables.iter();
            for callable in declared.filter(|callable| wanted.contains(&callable.name)) {
                let key = (folder, callable.holder, callable.name);
                note(&mut callables.exact, key, callable);
                if callable.holder.is_some() {
                    note(&mut callables.methods, (folder, callable.name), callable);
                }
            }
        }
        callables
    }

    /// Whether a call can return an error of the repository's own code. Only the package that
    /// declares a method can call it by a name in lower case, so that name is enough to find it.
    fn may_fail(&self, call: &Dropped, folder: u32, packages: &Packages) -> bool {
        let (folder, holder) = match call.on {
            Holder::Package => (Some(folder), None),
            Holder::Type(of) => (Some(folder), Some(of)),
            Holder::Import(path) => (packages.get(&path).copied(), None),
            Holder::ImportedType(path, of) => (packages.get(&path).copied(), Some(of)),
            Holder::Unknown => {
                let outcome = self.methods.get(&(folder, call.name));
                return self.is_sure(folder, outcome);
            }
        };
        folder.is_some_and(|folder| {
            let outcome = self.exact.get(&(folder, holder, call.name));
            self.is_sure(folder, outcome)
        })
    }

    fn is_sure(&self, folder: u32, outcome: Option<&Outcome>) -> bool {
        outcome.is_some_and(|outcome| outcome.all_return_error && outcome.any_may_fail)
            && !self.unsure.contains(&folder)
    }
}

fn note<T: Eq + Hash>(outcomes: &mut Outcomes<T>, key: T, callable: &Callable) {
    let outcome = outcomes.entry(key).or_insert(Outcome {
        all_return_error: true,
        any_may_fail: false,
    });
    outcome.all_return_error &= callable.returns_error;
    outcome.any_may_fail |= callable.may_fail;
}

/// The folders of packages by the paths that import them.
type Packages = HashMap<u32, u32, BuildHasherDefault<Spread>>;

/// Finds the packages in some folders with the `go.mod` files around them.
fn packages(folders: &HashSet<&str>) -> Packages {
    let around: HashSet<&str> = folders
        .iter()
        .flat_map(|folder| std::iter::once(*folder).chain(ancestors(folder)))
        .collect();
    let around: Vec<&str> = around.into_iter().collect();
    let modules = in_parallel(around.len(), Work::Reads, |range| {
        let folders = around[range].iter();
        folders
            .filter_map(|&folder| Some((folder, module_of(folder)?)))
            .collect::<Vec<_>>()
    });
    let modules: HashMap<&str, String> = modules.into_iter().flatten().collect();
    let mut packages = Packages::default();
    for &folder in folders {
        let mut around = std::iter::once(folder).chain(ancestors(folder));
        let module = around.find_map(|root| Some((root, modules.get(root)?)));
        if let Some((root, module)) = module {
            let path = format!("{module}{}", &folder[root.len()..]);
            packages.insert(name_hash(path.as_bytes()), name_hash(folder.as_bytes()));
        }
    }
    packages
}

/// The path that the `go.mod` in a folder gives its module.
fn module_of(folder: &str) -> Option<String> {
    let text = fs::read_to_string(format!("{folder}/go.mod")).ok()?;
    let mut lines = text.lines();
    let path = lines.find_map(|line| line.trim().strip_prefix("module "))?;
    let path = path.split("//").next()?.trim();
    Some(path.trim_matches(['"', '`']).to_owned())
}

/// Finds the calls that drop an error of the repository's own code.
pub(crate) fn check(tree: &Tree) -> Vec<Problem> {
    let checked = || {
        let files = tree.files.iter().enumerate();
        files.filter(|(_, file)| file.is_checked && !file.summary.results.dropped.is_empty())
    };
    let calls = || checked().flat_map(|(_, file)| &file.summary.results.dropped);
    let wanted: Numbers = calls().map(|call| call.name).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let callables = Callables::new(tree, &wanted);
    let imported: Numbers = calls()
        .filter(|call| is_imported(call.on))
        .map(|call| call.name)
        .collect();
    let packages = packages(&folders_with(tree, |callable| {
        callable.may_fail && imported.contains(&callable.name)
    }));
    let mut problems = Vec::new();
    for (index, file) in checked() {
        let folder = folder_hash(&file.path);
        for call in &file.summary.results.dropped {
            if callables.may_fail(call, folder, &packages) {
                problems.push(Problem {
                    file: index,
                    spot: call.spot,
                    rule: Rule::SwallowedError,
                    subject: String::new(),
                    message: if call.is_waiting { WAITING } else { DROPPED }.to_owned(),
                });
            }
        }
    }
    problems
}

/// The folders of the files that declare something which `suits`.
fn folders_with<'a>(tree: &Tree<'a>, suits: impl Fn(&Callable) -> bool) -> HashSet<&'a str> {
    let files = tree.files.iter();
    files
        .filter(|file| file.summary.results.callables.iter().any(&suits))
        .map(|file| parent(&file.path))
        .collect()
}

/// The files that weren't read and that may declare what the checked files call.
pub(crate) fn unread(tree: &Tree) -> Vec<usize> {
    let files = || {
        let files = tree.files.iter().enumerate();
        files.filter(|(_, file)| is_go(file.summary.language))
    };
    let checked = || files().filter(|(_, file)| file.is_checked);
    let calls = || checked().flat_map(|(_, file)| &file.summary.results.dropped);
    if calls().next().is_none() {
        return Vec::new();
    }
    let own = checked().filter(|(_, file)| !file.summary.results.dropped.is_empty());
    let mut wanted: Numbers = own.map(|(_, file)| folder_hash(&file.path)).collect();
    if calls().any(|call| is_imported(call.on)) {
        let packages = packages(&files().map(|(_, file)| parent(&file.path)).collect());
        wanted.extend(calls().filter_map(|call| match call.on {
            Holder::Import(path) | Holder::ImportedType(path, _) => packages.get(&path),
            _ => None,
        }));
    }
    files()
        .filter(|(_, file)| !file.is_read && wanted.contains(&folder_hash(&file.path)))
        .map(|(index, _)| index)
        .collect()
}

fn is_imported(on: Holder) -> bool {
    matches!(on, Holder::Import(_) | Holder::ImportedType(..))
}

fn is_go(language: &str) -> bool {
    language == "Go"
}

fn folder_hash(path: &str) -> u32 {
    name_hash(parent(path).as_bytes())
}
