//! What a `package.json` and a `tsconfig.json` say about imports.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

use serde_json::Value;

use crate::{
    parallel::{Work, in_parallel},
    tree::{ancestors, join, parent},
};

const DEPENDENCIES: &[&str] = &[
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];
const COMPILER_SETTINGS: &[&str] = &["tsconfig.json", "jsconfig.json"];
const LONGEST_CHAIN: usize = 8;

#[derive(Debug, Default)]
pub(crate) struct Package {
    pub(crate) name: String,
    dependencies: Vec<String>,
    /// Its names for its own files, such as `#lib/*`.
    aliases: Vec<Alias>,
    /// It can't be read, so nothing is known about its dependencies.
    is_unreadable: bool,
    /// Others can install it, so its exports are for them.
    pub(crate) is_library: bool,
}

impl Package {
    /// Reads a `package.json`, or returns `None` if it isn't one.
    fn read(text: &str, folder: &str) -> Option<Self> {
        if text.trim().is_empty() {
            return Some(Self::default());
        }
        let value: Value = serde_json::from_str(text).ok()?;
        let value = value.as_object()?;
        let mut dependencies = Vec::new();
        for key in DEPENDENCIES {
            let listed = value.get(*key).and_then(Value::as_object);
            dependencies.extend(listed.into_iter().flatten().map(|(name, _)| name.clone()));
        }
        let is_private = value.get("private").and_then(Value::as_bool) == Some(true);
        let has_entry = ["main", "module", "exports", "types", "browser"]
            .iter()
            .any(|key| value.contains_key(*key));
        let name = value.get("name").and_then(Value::as_str);
        Some(Self {
            name: name.unwrap_or_default().to_owned(),
            dependencies,
            aliases: own_aliases(value.get("imports"), folder),
            is_unreadable: false,
            is_library: has_entry && !is_private,
        })
    }

    pub(crate) fn declares(&self, package: &str) -> bool {
        self.is_unreadable || self.dependencies.iter().any(|name| name == package)
    }
}

/// Where an alias such as `@/*` leads.
#[derive(Debug, Clone)]
struct Alias {
    start: String,
    end: String,
    is_exact: bool,
    /// The paths that it stands for, with the same `*`.
    paths: Vec<String>,
}

impl Alias {
    fn new(pattern: &str, paths: Vec<String>) -> Self {
        let (start, end) = pattern.split_once('*').unwrap_or((pattern, ""));
        Self {
            start: start.to_owned(),
            end: end.to_owned(),
            is_exact: !pattern.contains('*'),
            paths,
        }
    }
}

/// The settings of the packages and compilers around the files. Each one is read once.
#[derive(Default)]
pub(crate) struct Manifests {
    packages: HashMap<String, Package>,
    aliases: HashMap<String, Vec<Alias>>,
}

impl Manifests {
    /// Reads everything that some files could need.
    pub(crate) fn around_all<'a>(files: impl Iterator<Item = &'a str>) -> Self {
        let mut seen = HashSet::new();
        let mut folders = Vec::new();
        for file in files {
            folders.extend(ancestors(file).take_while(|folder| seen.insert(*folder)));
        }
        let read = in_parallel(folders.len(), Work::Reads, |range| {
            let folders = folders[range].iter();
            folders
                .map(|folder| (*folder, read_package(folder), read_aliases(folder)))
                .collect::<Vec<_>>()
        });
        let mut manifests = Self::default();
        for (folder, package, aliases) in read.into_iter().flatten() {
            manifests
                .packages
                .extend(package.map(|package| (folder.to_owned(), package)));
            manifests
                .aliases
                .extend(aliases.map(|aliases| (folder.to_owned(), aliases)));
        }
        manifests
    }

    /// The packages around a file, from the nearest, with their folders.
    pub(crate) fn around<'a>(
        &'a self,
        file: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a Package)> {
        ancestors(file).filter_map(|folder| {
            let package = self.packages.get(folder)?;
            Some((folder, package))
        })
    }

    /// The folder of the package in the repository that an import names, and what follows the name.
    pub(crate) fn folder_of<'a>(&'a self, from: &'a str) -> Option<(&'a str, &'a str)> {
        let mut packages = self.packages.iter();
        packages.find_map(|(folder, package)| {
            let below = from.strip_prefix(package.name.as_str())?;
            let is_whole = below.is_empty() || below.starts_with('/');
            let is_named = is_whole && !package.name.is_empty();
            is_named.then_some((folder.as_str(), below))
        })
    }

    /// The file of a package in the repository that an import such as `@acme/ui/styles.css` means.
    pub(crate) fn file_of(&self, from: &str) -> Option<String> {
        let mut packages = self.packages.iter();
        packages.find_map(|(folder, package)| {
            let below = from
                .strip_prefix(package.name.as_str())?
                .strip_prefix('/')?;
            let paths = exported(folder, below)
                .into_iter()
                .chain([below.to_owned()]);
            let mut paths = paths.map(|path| join(folder, &path));
            paths.find(|path| Path::new(path).is_file())
        })
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = &Package> {
        self.packages.values()
    }

    /// The paths that an alias turns an import into.
    pub(crate) fn follow_alias(&self, file: &str, from: &str) -> Vec<String> {
        let nearest = ancestors(file).find_map(|folder| self.aliases.get(folder));
        let package = self.around(file).next();
        let own = package.map_or(&[][..], |(_, package)| &package.aliases);
        let mut best: Option<(&Alias, &str)> = None;
        for alias in nearest.into_iter().flatten().chain(own) {
            let inner = from
                .strip_prefix(&alias.start)
                .and_then(|rest| rest.strip_suffix(&alias.end));
            let Some(inner) = inner.filter(|inner| inner.is_empty() || !alias.is_exact) else {
                continue;
            };
            if best.is_none_or(|(other, _)| alias.start.len() > other.start.len()) {
                best = Some((alias, inner));
            }
        }
        best.map_or_else(Vec::new, |(alias, inner)| {
            let paths = alias.paths.iter();
            paths.map(|path| path.replacen('*', inner, 1)).collect()
        })
    }
}

/// Reads a file that is seldom there, which is quicker to ask for than to open.
fn read(path: &str) -> Option<String> {
    let is_there = Path::new(path).exists();
    is_there.then(|| fs::read_to_string(path).ok()).flatten()
}

/// Reads the `package.json` in a folder, if there is one.
/// The files that a package gives out under a name.
fn exported(folder: &str, name: &str) -> Vec<String> {
    let text = read(&format!("{folder}/package.json")).unwrap_or_default();
    let manifest: Option<Value> = serde_json::from_str(&text).ok();
    let exports = manifest
        .as_ref()
        .and_then(|manifest| manifest.get("exports"));
    let mut paths = Vec::new();
    if let Some(target) = exports.and_then(|exports| exports.get(format!("./{name}"))) {
        collect_paths(target, &mut paths);
    }
    paths.into_iter().map(str::to_owned).collect()
}

fn read_package(folder: &str) -> Option<Package> {
    let text = read(&format!("{folder}/package.json"))?;
    Some(Package::read(&text, folder).unwrap_or_else(|| Package {
        is_unreadable: true,
        ..Package::default()
    }))
}

/// Reads the `imports` of a `package.json`, whose values are paths or paths by condition.
fn own_aliases(imports: Option<&Value>, folder: &str) -> Vec<Alias> {
    let imports = imports.and_then(Value::as_object).into_iter().flatten();
    imports
        .map(|(pattern, target)| {
            let mut paths = Vec::new();
            collect_paths(target, &mut paths);
            Alias::new(
                pattern,
                paths.iter().map(|path| join(folder, path)).collect(),
            )
        })
        .collect()
}

fn collect_paths<'a>(target: &'a Value, paths: &mut Vec<&'a str>) {
    match target {
        Value::String(path) if path.starts_with('.') => paths.push(path),
        Value::Array(targets) => targets
            .iter()
            .for_each(|target| collect_paths(target, paths)),
        Value::Object(targets) => targets
            .values()
            .for_each(|target| collect_paths(target, paths)),
        _ => {}
    }
}

/// Reads the aliases that the compiler settings in a folder define, or returns `None` if there
/// are no settings.
fn read_aliases(folder: &str) -> Option<Vec<Alias>> {
    let mut found = None;
    for name in COMPILER_SETTINGS {
        let mut path = format!("{folder}/{name}");
        for _ in 0..LONGEST_CHAIN {
            let Some(settings) = read_settings(&path) else {
                break;
            };
            let aliases: &mut Vec<Alias> = found.get_or_insert_default();
            if aliases.is_empty() {
                aliases.extend(aliases_in(&settings, parent(&path)));
            }
            let referenced = settings.get("references").and_then(Value::as_array);
            for reference in referenced.into_iter().flatten() {
                let Some(other) = reference.get("path").and_then(Value::as_str) else {
                    continue;
                };
                let path = join(parent(&path), other);
                if parent(&path) == folder
                    && let Some(settings) = read_settings(&path)
                {
                    aliases.extend(aliases_in(&settings, folder));
                }
            }
            let Some(base) = settings.get("extends").and_then(Value::as_str) else {
                break;
            };
            if !base.starts_with('.') {
                break;
            }
            path = join(parent(&path), base);
            if !path.ends_with(".json") {
                path.push_str(".json");
            }
        }
    }
    found
}

fn aliases_in(settings: &Value, folder: &str) -> Vec<Alias> {
    let options = settings.get("compilerOptions");
    let option = |name: &str| options.and_then(|options| options.get(name));
    let base = option("baseUrl").and_then(Value::as_str);
    let root = join(folder, base.unwrap_or("."));
    let mut aliases = Vec::new();
    for (pattern, paths) in option("paths")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let paths = paths.as_array().into_iter().flatten();
        let paths = paths.filter_map(Value::as_str);
        let paths = paths.map(|path| join(&root, path)).collect();
        aliases.push(Alias::new(pattern, paths));
    }
    if base.is_some() {
        aliases.push(Alias::new("*", vec![format!("{root}/*")]));
    }
    aliases
}

fn read_settings(path: &str) -> Option<Value> {
    let text = read(path)?;
    read_json(&text)
}

/// Reads JSON that can have comments and trailing commas.
pub fn read_json(text: &str) -> Option<Value> {
    serde_json::from_str(&without_comments(text)).ok()
}

/// Turns JSON with comments and trailing commas into plain JSON.
fn without_comments(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let length = if first == '"' {
            string_length(rest)
        } else if rest.starts_with("//") {
            rest = rest.find('\n').map_or("", |end| &rest[end..]);
            continue;
        } else if rest.starts_with("/*") {
            rest = rest.find("*/").map_or("", |end| &rest[end + 2..]);
            continue;
        } else {
            first.len_utf8()
        };
        if matches!(first, '}' | ']') && plain.trim_end().ends_with(',') {
            plain.truncate(plain.trim_end().len() - 1);
        }
        plain.push_str(&rest[..length]);
        rest = &rest[length..];
    }
    plain
}

fn string_length(text: &str) -> usize {
    let mut is_escaped = false;
    for (at, letter) in text.char_indices().skip(1) {
        match letter {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::{Package, without_comments};

    #[test]
    fn comments_and_trailing_commas_are_removed_outside_strings() {
        let text = "{\n  // a\n  \"@/*\": [\"/*b*/\", /* c */ ],\n}";
        let value: serde_json::Value = serde_json::from_str(&without_comments(text)).unwrap();
        assert_eq!(value["@/*"][0], "/*b*/");
    }

    #[test]
    fn a_package_that_others_can_install_is_a_library() {
        let read = |text: &str| Package::read(text, "/a").unwrap();
        assert!(read(r#"{"main": "a.js"}"#).is_library);
        assert!(!read(r#"{"main": "a.js", "private": true}"#).is_library);
        assert!(!read("").is_library);
        assert!(read(r#"{"devDependencies": {"a": "1"}}"#).declares("a"));
        assert!(Package::read("[", "/a").is_none());
    }
}
