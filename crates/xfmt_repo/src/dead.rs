//! Finds code and files that nothing in a repository uses.

use std::collections::{HashMap, HashSet};

use xfmt_lint::{Definition, DefinitionKind, Rule, Spot, name_hash};

use crate::{
    Known, Problem, Search, Surroundings, View, cargo,
    conventions::{is_called_by_framework, is_entry, is_settings, is_test},
    hashing::Numbers,
    manifest::Manifests,
    parallel::{Work, beside, in_parallel},
    python::is_python,
    requirements,
    tree::{Tree, name},
    uses::{Uses, stem},
};

/// The shortest start or end of a name that a program could put together with another part.
const SHORTEST_AFFIX: usize = 4;

struct Candidate<'a> {
    file: usize,
    definition: &'a Definition,
    name: String,
}

/// Everything that says whether something is used.
pub(crate) struct Repository<'a> {
    pub(crate) tree: &'a Tree<'a>,
    pub(crate) manifests: &'a Manifests,
    pub(crate) uses: &'a Uses<'a>,
    pub(crate) surroundings: &'a Surroundings<'a>,
}

impl<'a> Repository<'a> {
    pub(crate) fn check(&self, problems: &mut Vec<Problem>) {
        let tree = self.tree;
        let is_whole = self.surroundings.view == View::Repository;
        let list_files = || is_whole.then(|| self.unused_files());
        let (files, mut candidates) = beside(list_files, || self.unmentioned());
        let mut files = files.unwrap_or_default();
        if candidates.is_empty() && files.is_empty() {
            return;
        }
        let mut search = Search {
            names: candidates.iter().map(|found| found.name.clone()).collect(),
            files: files
                .iter()
                .map(|&file| stem(&tree.files[file].path).to_owned())
                .collect(),
        };
        (self.surroundings.narrow)(&mut search);
        let names: HashSet<&str> = search.names.iter().map(String::as_str).collect();
        candidates.retain(|found| names.contains(found.name.as_str()));
        let stems: HashSet<&str> = search.files.iter().map(String::as_str).collect();
        files.retain(|&file| stems.contains(stem(&tree.files[file].path)));
        for &file in &files {
            problems.push(Problem {
                file,
                spot: Spot { line: 1, column: 1 },
                rule: Rule::UnusedFile,
                subject: String::new(),
                message:
                    "Nothing imports this file. Delete it, or list it in `used-elsewhere` if other \
                          code does."
                        .to_owned(),
            });
        }
        candidates.retain(|found| files.binary_search(&found.file).is_err());
        for Candidate {
            file,
            definition,
            name,
        } in candidates
        {
            let kind = match definition.kind {
                DefinitionKind::Function => "function",
                DefinitionKind::Class => "class",
                DefinitionKind::Constant => "constant",
                DefinitionKind::Type => "type",
            };
            problems.push(Problem {
                file,
                spot: definition.spot,
                rule: Rule::DeadCode,
                message: format!(
                    "Nothing uses the {kind} `{name}`. Delete it, or list it in `used-elsewhere` \
                     if other code does."
                ),
                subject: name,
            });
        }
    }

    /// The definitions whose names appear nowhere else in the files.
    fn unmentioned(&self) -> Vec<Candidate<'a>> {
        let tree = self.tree;
        let mut found = Vec::new();
        let mut libraries = HashMap::new();
        for (file, known) in tree.files.iter().enumerate() {
            let has_dynamic_names = known.summary.links.has_open_exports;
            if known.is_checked
                && !is_component(&known.path)
                && !known.summary.is_sample
                && !has_dynamic_names
                && !name(&known.path).contains(".d.")
            {
                for definition in &known.summary.links.unused {
                    let is_for_others = definition.is_public
                        && (self.surroundings.view != View::Repository
                            || (!is_rust(known) && is_entry(&known.path))
                            || *libraries
                                .entry(crate::tree::parent(&known.path))
                                .or_insert_with(|| self.is_library(known)));
                    if !is_for_others {
                        found.push((file, definition));
                    }
                }
            }
        }
        if found.is_empty() {
            return Vec::new();
        }
        let names: Numbers = found.iter().map(|(_, found)| found.name).collect();
        let mentions = self.count(&names);
        found.retain(|&(file, definition)| {
            if definition.is_public && self.uses.has_whole(file) {
                return false;
            }
            !mentions.contains(&definition.name)
                || (definition.is_public
                    && tree.summary(file).language == "TypeScript"
                    && !self.uses.has_export(file, definition.name))
        });
        let named = in_parallel(found.len(), Work::Looks, |range| {
            let named = found[range].iter().map(|&(file, definition)| Candidate {
                file,
                definition,
                name: tree.summary(file).links.name(definition).to_owned(),
            });
            let named = named.filter(|found| {
                let path = &tree.files[found.file].path;
                let is_setting =
                    found.definition.kind == DefinitionKind::Constant && is_settings(path);
                !found.name.is_empty() && !is_called_by_framework(&found.name) && !is_setting
            });
            named.collect::<Vec<_>>()
        });
        let mut candidates: Vec<_> = named.into_iter().flatten().collect();
        let affixes: Numbers = candidates
            .iter()
            .flat_map(|found| affixes(&found.name))
            .collect();
        let mentioned = self.count(&affixes);
        candidates.retain(|found| !affixes_of(&found.name, &mentioned));
        candidates
    }

    pub(crate) fn is_library(&self, known: &Known) -> bool {
        if is_rust(known) {
            return cargo::is_library(self.tree, &known.path);
        }
        if is_test(&known.path) {
            return false;
        }
        if is_python(&known.path) {
            return requirements::is_library(self.tree, &known.path);
        }
        let nearest = self.manifests.around(&known.path).next();
        nearest.is_some_and(|(_, package)| package.is_library)
    }

    /// The scripts and components that no import leads to and no text mentions.
    fn unused_files(&self) -> Vec<usize> {
        let tree = self.tree;
        let mut libraries = HashMap::new();
        let mut found: Vec<usize> = Vec::new();
        for (file, known) in tree.files.iter().enumerate() {
            let is_component = is_component(&known.path);
            let is_module = known.summary.language == "TypeScript"
                && !known.summary.links.exports.is_empty()
                && !known.summary.links.has_open_exports;
            if known.is_checked
                && !self.uses.has_file(file)
                && (is_module || is_component)
                && !known.summary.is_sample
                && !known.path.ends_with(".html")
                && !is_entry(&known.path)
                && !is_test(&known.path)
                && !name(&known.path).contains(".d.")
                && self.manifests.around(&known.path).next().is_some()
                && !*libraries
                    .entry(crate::tree::parent(&known.path))
                    .or_insert_with(|| self.is_library(known))
            {
                found.push(file);
            }
        }
        let mut stems: Numbers = found
            .iter()
            .map(|&file| stem_hash(&tree.files[file].path))
            .collect();
        for known in tree.files {
            for file in &known.summary.files {
                stems.remove(file);
            }
        }
        found.retain(|&file| stems.contains(&stem_hash(&tree.files[file].path)));
        found
    }

    /// Finds which of some names the files mention, apart from what they define and don't use.
    fn count(&self, names: &Numbers) -> Numbers {
        let mut sieve = vec![false; 1 << 16];
        for name in names {
            sieve[usize::from(low(*name))] = true;
        }
        let found = in_parallel(self.tree.files.len(), Work::Looks, |range| {
            let mut found = Numbers::default();
            for file in range {
                let summary = self.tree.summary(file);
                let own = summary.links.unused.iter().map(|own| own.name);
                let own: Numbers = own.collect();
                let known = summary.mentions.iter();
                for mention in known.filter(|name| sieve[usize::from(low(**name))]) {
                    if names.contains(mention) && !own.contains(mention) {
                        found.insert(*mention);
                    }
                }
            }
            found
        });
        found.into_iter().flatten().collect()
    }
}

/// The lower half of a hash.
fn low(hash: u32) -> u16 {
    let bytes = hash.to_le_bytes();
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn affixes_of(name: &str, mentioned: &Numbers) -> bool {
    affixes(name).any(|affix| mentioned.contains(&affix))
}

/// The starts of a name that end with `_`, and its ends that start with one.
fn affixes(name: &str) -> impl Iterator<Item = u32> {
    name.match_indices('_').flat_map(move |(at, _)| {
        [&name[..=at], &name[at..]]
            .into_iter()
            .filter(|part| part.len() >= SHORTEST_AFFIX && part.len() < name.len())
            .map(|part| name_hash(part.as_bytes()))
    })
}

fn is_rust(known: &Known) -> bool {
    known.summary.language == "Rust"
}

fn is_component(path: &str) -> bool {
    path.ends_with(".svelte") || path.ends_with(".vue")
}

/// The hash of a file's name without its extension.
fn stem_hash(path: &str) -> u32 {
    name_hash(stem(path).as_bytes())
}
