//! Finds fields of Go structs that nothing in their package reads.

use std::collections::{HashMap, HashSet};

use xfmt_lint::{Field, Rule};

use crate::{
    Known, Problem, Search,
    hashing::Numbers,
    tree::{Tree, parent},
};

/// What all files of a package do with some names.
#[derive(Default)]
struct Package {
    read: Numbers,
    set: Numbers,
    rebuilt: Numbers,
    types: Numbers,
    copied: Numbers,
    is_unsafe: bool,
    compares: bool,
    is_known: bool,
}

struct Candidate<'a> {
    file: usize,
    field: &'a Field,
    is_set: bool,
}

pub(crate) fn check(tree: &Tree, narrow: &dyn Fn(&mut Search), problems: &mut Vec<Problem>) {
    let mut found = unread(tree);
    if found.is_empty() {
        return;
    }
    let mut search = Search {
        names: found
            .iter()
            .map(|found| found.field.text.to_string())
            .collect(),
        files: Vec::new(),
    };
    narrow(&mut search);
    let names: HashSet<&str> = search.names.iter().map(String::as_str).collect();
    found.retain(|found| names.contains(&*found.field.text));
    for Candidate {
        file,
        field,
        is_set,
    } in found
    {
        let name = &field.text;
        let message = if is_set {
            format!(
                "Nothing reads the field `{name}`, which only gets a value. Use it, or delete it."
            )
        } else {
            format!("Nothing uses the field `{name}`. Delete it.")
        };
        problems.push(Problem {
            file,
            spot: field.spot,
            rule: Rule::DeadCode,
            subject: name.to_string(),
            message,
        });
    }
}

fn unread<'a>(tree: &Tree<'a>) -> Vec<Candidate<'a>> {
    let mut packages: HashMap<&str, Package> = HashMap::new();
    for file in tree.files {
        if is_candidate(file) {
            packages
                .entry(parent(&file.path))
                .or_insert_with(|| Package {
                    is_known: true,
                    ..Package::default()
                });
        }
    }
    if packages.is_empty() {
        return Vec::new();
    }
    let by_value = by_value(tree);
    for file in tree
        .files
        .iter()
        .filter(|file| file.summary.language == "Go")
    {
        let Some(package) = packages.get_mut(parent(&file.path)) else {
            continue;
        };
        let fields = &file.summary.fields;
        package.read.extend(&fields.read);
        package.set.extend(&fields.set);
        package.rebuilt.extend(&fields.rebuilt);
        package.types.extend(&fields.types);
        package.copied.extend(&fields.copied);
        package.is_unsafe |= fields.is_unsafe;
        package.compares |= fields.compares;
        package.is_known &= file.is_read;
    }
    for (folder, package) in &mut packages {
        let entries = tree.entries(folder);
        package.is_unsafe |= entries.iter().any(|name| name.ends_with(".s"));
        let mut files = entries.iter().filter(|name| name.ends_with(".go"));
        package.is_known &= files.all(|name| tree.get(&format!("{folder}/{name}")).is_some());
        package.compares |= !package.copied.is_subset(&package.types);
    }
    let mut found = Vec::new();
    for (file, known) in tree.files.iter().enumerate() {
        let Some(package) = packages.get(parent(&known.path)) else {
            continue;
        };
        if !is_candidate(known) || package.is_unsafe || !package.is_known {
            continue;
        }
        for field in &known.summary.fields.declared {
            let is_set = package.set.contains(&field.name);
            let is_whole = package.rebuilt.contains(&field.holder)
                || (is_set && (package.compares || by_value.contains(&field.holder)));
            if !package.read.contains(&field.name) && !is_whole {
                found.push(Candidate {
                    file,
                    field,
                    is_set,
                });
            }
        }
    }
    found
}

/// Tests declare fields to see what a function does with them.
fn is_candidate(file: &Known) -> bool {
    file.is_checked
        && !file.summary.is_sample
        && !file.summary.fields.declared.is_empty()
        && !file.path.ends_with("_test.go")
}

/// The structs that some file uses in another way than through a pointer.
fn by_value(tree: &Tree) -> Numbers {
    let files = || {
        tree.files
            .iter()
            .filter(|file| file.summary.language == "Go")
    };
    let holders = files().flat_map(|file| &file.summary.fields.declared);
    let holders: Numbers = holders.map(|field| field.holder).collect();
    let mut found = Numbers::default();
    for file in files() {
        let pointed = &file.summary.fields.pointed;
        let mentions = file.summary.mentions.iter();
        found.extend(
            mentions.filter(|name| holders.contains(name) && pointed.binary_search(name).is_err()),
        );
    }
    found
}
