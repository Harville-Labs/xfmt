//! Follows the imports of TypeScript, JavaScript, Svelte and Vue files.

use std::fs;

use memchr::memmem;

use crate::{
    manifest::Manifests,
    tree::{Target, Tree, ancestors, is_extension, join, name, parent},
};

/// What an import can leave out at the end of a path, in the order in which bundlers look.
const ENDINGS: &[&str] = &[
    "",
    ".ts",
    ".tsx",
    ".mts",
    ".cts",
    ".d.ts",
    ".js",
    ".jsx",
    ".mjs",
    ".cjs",
    ".svelte",
    ".vue",
    ".svelte.ts",
    ".svelte.js",
    ".json",
    "/index.ts",
    "/index.tsx",
    "/index.d.ts",
    "/index.js",
    "/index.jsx",
    "/index.mjs",
    "/index.svelte",
    "/index.vue",
];
/// The endings of compiled files, and those of the files that they are compiled from.
const COMPILED: &[(&str, &[&str])] = &[
    (".js", &[".ts", ".tsx", ".d.ts", ".js", ".jsx"]),
    (".jsx", &[".tsx", ".jsx"]),
    (".mjs", &[".mts", ".d.mts", ".mjs"]),
    (".cjs", &[".cts", ".d.cts", ".cjs"]),
    (".ts", &[".ts", ".d.ts"]),
    (".mts", &[".mts", ".d.mts"]),
    (".cts", &[".cts", ".d.cts"]),
];
const CONFIGURATIONS: &[&str] = &[
    "vite", "vitest", "svelte", "webpack", "rollup", "rolldown", "next", "nuxt", "astro", "jest",
    "babel", "metro", "rspack", "rsbuild", "tsup", "esbuild", "snowpack", "remix",
];
const BUILT_IN: &[&str] = &[
    "assert",
    "async_hooks",
    "buffer",
    "bun",
    "child_process",
    "cluster",
    "console",
    "constants",
    "crypto",
    "dgram",
    "diagnostics_channel",
    "dns",
    "domain",
    "events",
    "fs",
    "http",
    "http2",
    "https",
    "inspector",
    "module",
    "net",
    "os",
    "path",
    "perf_hooks",
    "process",
    "punycode",
    "querystring",
    "readline",
    "repl",
    "stream",
    "string_decoder",
    "sys",
    "timers",
    "tls",
    "trace_events",
    "tty",
    "url",
    "util",
    "v8",
    "vm",
    "wasi",
    "worker_threads",
    "zlib",
];

/// Where an import leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Destination {
    File(usize),
    /// A path in the repository with nothing there.
    Nothing,
    /// A package that no `package.json` around the file names.
    Undeclared(String),
    /// Somewhere that nobody can tell from the outside.
    Elsewhere,
}

pub(crate) struct Resolver<'a> {
    pub(crate) tree: &'a Tree<'a>,
    pub(crate) manifests: &'a Manifests,
}

impl Resolver<'_> {
    pub(crate) fn follow(&self, file: &str, written: &str) -> Destination {
        let from = written.split('?').next().unwrap_or_default();
        if from.is_empty() || from.contains([':', '!', '*', '\\']) {
            return Destination::Elsewhere;
        }
        if from.starts_with('.') {
            let first = from.split('/').next();
            if !matches!(first, Some("." | "..")) {
                return Destination::Elsewhere;
            }
            return self.path(&join(parent(file), from));
        }
        if from.starts_with('/') {
            return Destination::Elsewhere;
        }
        let aliased = self.manifests.follow_alias(file, from);
        let mut is_known_alias = false;
        for path in &aliased {
            match self.path(path) {
                Destination::File(index) => return Destination::File(index),
                Destination::Elsewhere => return Destination::Elsewhere,
                _ => is_known_alias |= self.tree.has_folder(parent(path)),
            }
        }
        if let Some(rest) = from.strip_prefix("$lib")
            && (rest.is_empty() || rest.starts_with('/'))
        {
            return self.library(file, rest);
        }
        match package_of(from) {
            Some(package) if self.is_undeclared(file, package) => {
                Destination::Undeclared(package.to_owned())
            }
            None if is_known_alias => Destination::Nothing,
            _ => Destination::Elsewhere,
        }
    }

    /// The paths that the start of a pattern leads to.
    pub(crate) fn start_of(&self, file: &str, start: &str) -> Vec<String> {
        let (folder, partial) = start.rsplit_once('/').unwrap_or(("", start));
        let folders = if folder.starts_with('.') {
            vec![join(parent(file), folder)]
        } else if start.starts_with('/') {
            let packages = self.manifests.around(file);
            packages.map(|(package, _)| join(package, folder)).collect()
        } else if let Some(rest) = folder.strip_prefix("$lib") {
            let packages = self.manifests.around(file);
            packages
                .map(|(package, _)| join(package, &format!("src/lib/{rest}")))
                .collect()
        } else {
            self.manifests.follow_alias(file, folder)
        };
        let starts = folders.into_iter();
        starts.map(|folder| format!("{folder}/{partial}")).collect()
    }

    /// Follows an import from `$lib`, which SvelteKit keeps in `src/lib`.
    fn library(&self, file: &str, rest: &str) -> Destination {
        let mut packages = self.manifests.around(file);
        let library = packages.find_map(|(folder, _)| {
            let library = format!("{folder}/src/lib");
            self.tree.has_folder(&library).then_some(library)
        });
        library.map_or(Destination::Elsewhere, |library| {
            self.path(&join(&library, rest))
        })
    }

    pub(crate) fn path(&self, path: &str) -> Destination {
        for (compiled, sources) in COMPILED {
            if let Some(stem) = path.strip_suffix(compiled)
                && let Target::File(file) = self.tree.find(stem, sources)
            {
                return Destination::File(file);
            }
        }
        if let Target::File(file) = self.tree.find(path, ENDINGS) {
            return Destination::File(file);
        }
        let stem = COMPILED
            .iter()
            .find_map(|(compiled, _)| path.strip_suffix(compiled));
        let is_generated = name(path).starts_with('$') || path.contains("/+types/");
        let may_be_there = || {
            self.tree.may_have(path, is_extension)
                || stem.is_some_and(|stem| self.tree.may_have(stem, is_extension))
                || self.tree.may_have(&format!("{path}/index"), is_extension)
                || self
                    .tree
                    .may_have(&format!("{path}/package.json"), is_extension)
        };
        if is_generated || may_be_there() {
            Destination::Elsewhere
        } else {
            Destination::Nothing
        }
    }

    fn is_undeclared(&self, file: &str, package: &str) -> bool {
        let mut around = self.manifests.around(file).peekable();
        if around.peek().is_none() || BUILT_IN.contains(&package) {
            return false;
        }
        let types = package.strip_prefix('@').map_or_else(
            || format!("@types/{package}"),
            |scoped| format!("@types/{}", scoped.replacen('/', "__", 1)),
        );
        if around.any(|(_, around)| around.declares(package) || around.declares(&types)) {
            return false;
        }
        !(self.manifests.all().any(|other| other.name == package)
            || self.is_described(package)
            || self.is_configured(file, package))
    }

    /// Whether a file has `declare module "name"`.
    fn is_described(&self, package: &str) -> bool {
        let mut files = self.tree.files.iter();
        files.any(|file| {
            let mut declared = file.summary.links.declared.iter();
            declared.any(|name| name.split('/').next() == package.split('/').next())
        })
    }

    /// Whether the settings of a bundler around the file could turn the name into something else.
    fn is_configured(&self, file: &str, package: &str) -> bool {
        ancestors(file).any(|folder| {
            let has = |name: &str| {
                self.tree
                    .may_have(&format!("{folder}/{name}"), is_extension)
            };
            has("deno")
                || has("import_map")
                || CONFIGURATIONS.iter().any(|tool| {
                    let path = format!("{folder}/{tool}.config");
                    self.tree.may_have(&path, is_extension) && mentions(&path, package)
                })
        })
    }
}

fn mentions(path: &str, package: &str) -> bool {
    ["ts", "js", "mjs", "mts", "cjs"].iter().any(|extension| {
        let text = fs::read(format!("{path}.{extension}")).unwrap_or_default();
        memmem::find_iter(&text, package).any(|at| {
            let is_edge = |byte: Option<&u8>| {
                byte.is_none_or(|byte| matches!(byte, b'"' | b'\'' | b':' | b' ' | b'/' | b'^'))
            };
            is_edge(at.checked_sub(1).and_then(|before| text.get(before)))
                && is_edge(text.get(at + package.len()))
        })
    })
}

/// The package that an import names, or `None` if no package can have that name.
fn package_of(from: &str) -> Option<&str> {
    let parts = if from.starts_with('@') { 2 } else { 1 };
    let end = from
        .match_indices('/')
        .nth(parts - 1)
        .map_or(from.len(), |(at, _)| at);
    let package = &from[..end];
    let plain = package.strip_prefix('@').unwrap_or(package);
    let has_scope = package.starts_with('@');
    let is_name = |part: &str| {
        part.starts_with(|first: char| first.is_ascii_lowercase() || first.is_ascii_digit())
            && part.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-._".contains(&byte)
            })
    };
    let count = plain.split('/').filter(|part| is_name(part)).count();
    (count == parts && plain.split('/').count() == parts && has_scope == (parts == 2))
        .then_some(package)
}

#[cfg(test)]
mod tests {
    use super::package_of;

    #[test]
    fn a_package_is_the_first_part_of_an_import() {
        assert_eq!(package_of("a"), Some("a"));
        assert_eq!(package_of("a.js/b/c"), Some("a.js"));
        assert_eq!(package_of("@a/b/c"), Some("@a/b"));
        for other in ["$app/state", "@/a", "~/a", "@a", "virtual", "A/b"] {
            let expected = (other == "virtual").then_some("virtual");
            assert_eq!(package_of(other), expected, "{other}");
        }
    }
}
