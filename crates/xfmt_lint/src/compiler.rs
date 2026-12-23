use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

/// Options that make TypeScript keep an import that nothing uses, because the module may do
/// something when it loads.
const KEEPING_OPTIONS: &[&str] = &[
    "verbatimModuleSyntax",
    "preserveValueImports",
    "importsNotUsedAsValues",
    "erasableSyntaxOnly",
];
const MAX_EXTENDS: usize = 8;

/// What the `tsconfig.json` files of a project say about unused imports.
#[derive(Default)]
pub(crate) struct Compilers {
    /// The folder that paths start from.
    pub(crate) base: PathBuf,
    folders: HashMap<PathBuf, bool>,
}

impl Compilers {
    /// Whether the compiler is known to drop the unused imports of a TypeScript file anyway, so
    /// that deleting one changes nothing at run time.
    pub(crate) fn drop_unused_imports(&mut self, file: &Path) -> bool {
        let is_typescript = file.extension().is_some_and(|extension| {
            ["ts", "tsx", "mts", "cts"]
                .iter()
                .any(|ts| extension == *ts)
        });
        let folder = file.parent().unwrap_or(Path::new(""));
        if !is_typescript {
            return false;
        }
        if let Some(&known) = self.folders.get(folder) {
            return known;
        }
        let is_dropped = fs::canonicalize(self.base.join(folder).join(".")).is_ok_and(|folder| {
            let nearest = folder
                .ancestors()
                .map(configs)
                .find(|found| !found.is_empty());
            nearest.is_some_and(|found| found.iter().all(|config| allows_dropping(config, 0)))
        });
        self.folders.insert(folder.to_owned(), is_dropped);
        is_dropped
    }
}

/// The TypeScript and Deno settings in a folder.
fn configs(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let is_typescript = name.starts_with("tsconfig") && name.ends_with(".json");
            is_typescript || matches!(&*name, "deno.json" | "deno.jsonc")
        })
        .map(|entry| entry.path())
        .collect()
}

/// Whether a file of settings and all that it extends are readable and keep the default.
fn allows_dropping(config: &Path, depth: usize) -> bool {
    let is_typescript = config
        .file_name()
        .is_some_and(|name| !name.to_string_lossy().starts_with("deno"));
    if depth > MAX_EXTENDS || !is_typescript {
        return false;
    }
    let Ok(source) = fs::read_to_string(config) else {
        return false;
    };
    let strings = strings(&source);
    if strings
        .iter()
        .any(|(text, _)| KEEPING_OPTIONS.contains(text))
    {
        return false;
    }
    let folder = config.parent().unwrap_or(Path::new(""));
    let extended = strings
        .iter()
        .position(|(text, is_key)| *is_key && *text == "extends");
    let Some(extended) = extended else {
        return true;
    };
    strings[extended + 1..]
        .iter()
        .take_while(|(_, is_key)| !is_key)
        .all(|(target, _)| {
            let path = folder.join(target);
            let with_extension = folder.join(format!("{target}.json"));
            target.starts_with('.')
                && if path.is_file() {
                    allows_dropping(&path, depth + 1)
                } else {
                    allows_dropping(&with_extension, depth + 1)
                }
        })
}

/// The strings in JSON with comments, and whether each is a key.
fn strings(source: &str) -> Vec<(&str, bool)> {
    let bytes = source.as_bytes();
    let mut strings: Vec<(&str, bool)> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &source.as_bytes()[at..];
        let skipped = if rest.starts_with(b"//") {
            memchr::memchr(b'\n', rest)
        } else if rest.starts_with(b"/*") {
            memchr::memmem::find(rest, b"*/").map(|end| end + 2)
        } else if rest[0] == b'"' {
            let end = end_of_string(rest);
            strings.push((source.get(at + 1..at + end).unwrap_or_default(), false));
            Some(end + 1)
        } else {
            if rest[0] == b':'
                && let Some(last) = strings.last_mut()
            {
                last.1 = true;
            }
            Some(1)
        };
        at += skipped.unwrap_or(rest.len());
    }
    strings
}

fn end_of_string(text: &[u8]) -> usize {
    let mut at = 1;
    while at < text.len() && text[at] != b'"' {
        at += if text[at] == b'\\' { 2 } else { 1 };
    }
    at
}

#[cfg(test)]
mod tests {
    use super::strings;

    #[test]
    fn strings_in_comments_are_not_settings() {
        let source = "{ // \"a\": 1\n \"b\": [\"c\", /* \"d\" */ \"e//\"], \"f\\\"\": \"g\" }";
        let expected = [
            ("b", true),
            ("c", false),
            ("e//", false),
            ("f\\\"", true),
            ("g", false),
        ];
        assert_eq!(strings(source), expected);
    }
}
