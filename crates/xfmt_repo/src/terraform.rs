//! Compares the names that the Terraform files of a folder set and use.

use std::collections::{HashMap, HashSet};

use xfmt_lint::{Address, Rule};

use crate::{
    Known, Problem,
    tree::{Tree, name, parent},
};

/// Files that a folder can also have, and that xfmt doesn't read.
const OTHERS: &[&str] = &[".tf.json", ".tofu", ".tofu.json"];

/// The files of one module, by their place in the list of all files.
type Modules<'a> = HashMap<&'a str, Vec<usize>>;

fn modules<'a>(tree: &Tree<'a>) -> Modules<'a> {
    let mut modules = Modules::new();
    for (index, file) in tree.files.iter().enumerate() {
        if is_terraform(file) {
            modules.entry(parent(&file.path)).or_default().push(index);
        }
    }
    modules
}

fn is_terraform(file: &Known) -> bool {
    file.summary.language == "Terraform" && file.path.ends_with(".tf")
}

/// The files that share a folder with one that a run on a part of a repository is about.
pub(crate) fn unread(tree: &Tree) -> Vec<usize> {
    let is_read = |&file: &usize| tree.files[file].is_read;
    let modules = modules(tree).into_values();
    let started = modules.filter(|files| files.iter().any(is_read));
    started.flatten().filter(|file| !is_read(file)).collect()
}

pub(crate) fn check(tree: &Tree) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (folder, files) in modules(tree) {
        let found = check_module(tree, &files);
        if !found.is_empty() && is_whole(tree, folder, files.len()) {
            problems.extend(found);
        }
    }
    problems
}

/// Whether every file of a module was read.
fn is_whole(tree: &Tree, folder: &str, count: usize) -> bool {
    let entries = tree.entries(folder);
    let has_others = entries
        .iter()
        .any(|entry| OTHERS.iter().any(|ending| entry.ends_with(ending)));
    let on_disk = entries.iter().filter(|entry| entry.ends_with(".tf"));
    !has_others && on_disk.count() <= count
}

fn check_module(tree: &Tree, files: &[usize]) -> Vec<Problem> {
    let summary = |file: usize| &tree.summary(file).terraform;
    if files
        .iter()
        .any(|&file| summary(file).is_unclear || !tree.files[file].is_read)
    {
        return Vec::new();
    }
    let used: HashSet<&str> = files
        .iter()
        .flat_map(|&file| &summary(file).used)
        .map(|address| address.name.as_str())
        .collect();
    let mut set: HashMap<&str, usize> = HashMap::new();
    let mut found = Vec::new();
    let mut report = |file: usize, rule: Rule, address: &Address, message: String| {
        if tree.files[file].is_checked {
            found.push(Problem {
                file,
                spot: address.spot,
                rule,
                subject: address.name.clone(),
                message,
            });
        }
    };
    for &file in files {
        for address in &summary(file).set {
            let shown = &address.name;
            if is_override(&tree.files[file].path) {
                set.entry(shown).or_insert(file);
                continue;
            }
            if let Some(&first) = set.get(shown.as_str())
                && !is_override(&tree.files[first].path)
            {
                let first = name(&tree.files[first].path);
                let message = format!(
                    "`{shown}` is already set in `{first}`, and a module can only set it once. Rename or delete one of them."
                );
                report(file, Rule::Redefinition, address, message);
            }
            set.insert(shown, file);
            let is_private = shown.starts_with("var.") || shown.starts_with("local.");
            if is_private && !used.contains(shown.as_str()) {
                let message = format!("Nothing in this module reads `{shown}`. Delete it.");
                report(file, Rule::UnusedVariable, address, message);
            }
        }
    }
    let mut reported = HashSet::new();
    for &file in files {
        for address in &summary(file).used {
            let shown = address.name.as_str();
            if !set.contains_key(shown) && reported.insert(shown) {
                let message = format!(
                    "No file in this folder sets `{shown}`, so Terraform stops here. Correct the name, or add it."
                );
                report(file, Rule::UndefinedName, address, message);
            }
        }
    }
    found
}

/// Whether Terraform merges a file into the others instead of adding it to them.
fn is_override(path: &str) -> bool {
    let name = name(path);
    name == "override.tf" || name.ends_with("_override.tf")
}
