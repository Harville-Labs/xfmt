//! Finds where the project declares the names that a type checker mentions.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use ignore::WalkBuilder;
use memchr::memmem;
use xfmt_lint::Spot;

use super::{
    clues::Language,
    source::{after_brackets, is_word, words},
};

/// How much of a type to read for its fields.
const BLOCK: usize = 60;
const MODIFIERS: [&str; 18] = [
    "public",
    "private",
    "protected",
    "static",
    "async",
    "readonly",
    "abstract",
    "override",
    "export",
    "default",
    "declare",
    "get",
    "pub",
    "crate",
    "super",
    "const",
    "unsafe",
    "extern",
];

#[derive(Debug)]
pub(super) struct Declaration {
    pub(super) language: Language,
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) spot: Spot,
    pub(super) is_type: bool,
    /// The lines that a method is in, as far as they name its type.
    owner: String,
    /// The parameters of a function, or the fields of a type.
    takes: String,
    returns: String,
}

/// What a declaration has to say to be the one that an error is about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Proof {
    /// The parameter, if the checker names it, and its type.
    Takes(Option<String>, String),
    Returns(String),
    HasParameter(String),
    LacksParameter(String),
    /// Whether the checker writes it with parameters, as in `Row<T>`.
    IsType(bool),
    Exists,
}

impl Declaration {
    pub(super) fn is_in(&self, owner: &str) -> bool {
        words(&self.owner).any(|word| word == owner)
    }

    /// Whether a file could mean this one: it is in it, or the file names the module.
    pub(super) fn is_near(&self, path: &Path, source: &str) -> bool {
        let stem = |path: &Path| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        };
        let module = match stem(&self.path).as_deref() {
            Some("__init__" | "index" | "mod" | "lib" | "main") | None => None,
            _ if self.language == Language::Go => None,
            Some(module) => Some(module.to_owned()),
        };
        let module = module.or_else(|| stem(self.path.parent()?));
        path == self.path
            || path.parent() == self.path.parent() && self.language == Language::Go
            || module.is_none_or(|module| module.is_empty() || source.contains(&module))
    }

    pub(super) fn proves(&self, proof: &Proof) -> bool {
        match proof {
            Proof::Takes(Some(parameter), wanted) => {
                let mut places = self.takes.match_indices(&**parameter).filter(|(at, _)| {
                    let before = self.takes[..*at].chars().next_back();
                    !before.is_some_and(is_word)
                });
                places.any(|(at, _)| {
                    let text = &self.takes[at + parameter.len()..];
                    let end = text.find([',', '\n']).unwrap_or(text.len());
                    text.trim_start().starts_with([':', '?']) && says(&text[..end], wanted)
                })
            }
            Proof::Takes(None, wanted) => says(&self.takes, wanted),
            Proof::Returns(given) => !self.is_type && says(&self.returns, given),
            Proof::IsType(is_generic) => {
                self.is_type && (!is_generic || self.takes.starts_with('<'))
            }
            Proof::HasParameter(name) => words(&self.takes).any(|word| word == name),
            Proof::LacksParameter(name) => words(&self.takes).all(|word| word != name),
            Proof::Exists => true,
        }
    }
}

/// Whether a declaration has every name of a type in it, whichever way it is written.
fn says(declared: &str, wanted: &str) -> bool {
    let plain = |word: &str| match word {
        "Optional" => "none".to_owned(),
        word => word.to_lowercase(),
    };
    let declared: BTreeSet<_> = words(declared).map(plain).collect();
    let mut wanted = words(wanted).map(plain).peekable();
    wanted.peek().is_some() && wanted.all(|word| declared.contains(&word))
}

/// Looks through the files that Git doesn't ignore.
pub(super) fn find(root: &Path, names: &BTreeSet<(Language, String)>) -> Vec<Declaration> {
    let mut declarations = Vec::new();
    if names.is_empty() {
        return declarations;
    }
    let mut walker = WalkBuilder::new(root);
    walker.filter_entry(|entry| entry.file_name() != "node_modules");
    for entry in walker.build().flatten() {
        let Some(language) = Language::of(entry.path()) else {
            continue;
        };
        let mut names = names.iter().filter(|name| name.0 == language).peekable();
        if names.peek().is_none() {
            continue;
        }
        let (Ok(source), Ok(path)) = (
            fs::read_to_string(entry.path()),
            entry.path().strip_prefix(root),
        ) else {
            continue;
        };
        for (_, name) in names {
            let places = memmem::find_iter(source.as_bytes(), name.as_bytes());
            declarations.extend(places.filter_map(|at| read(language, name, path, &source, at)));
        }
    }
    declarations
}

fn read(
    language: Language,
    name: &str,
    path: &Path,
    source: &str,
    at: usize,
) -> Option<Declaration> {
    let start = source[..at].rfind('\n').map_or(0, |at| at + 1);
    let before = &source[start..at];
    let after = &source[at + name.len()..];
    if before.ends_with(is_word) || after.starts_with(is_word) {
        return None;
    }
    let is_method = language == Language::Go && before.starts_with("func (");
    let keyword = words(before).last().unwrap_or_default();
    if !is_method && words(before).any(|word| word != keyword && !MODIFIERS.contains(&word)) {
        return None;
    }
    let is_after_keyword = before.trim_end().ends_with(keyword);
    let mut owner = String::new();
    let is_type = match keyword {
        _ if is_method => {
            before.clone_into(&mut owner);
            false
        }
        "type" if language != Language::Go => {
            after.trim_start().starts_with(['=', '<']).then_some(true)?
        }
        "class" | "interface" | "type" | "enum" | "struct" | "trait" if is_after_keyword => true,
        "def" | "fn" | "func" | "function" if is_after_keyword => false,
        "const" | "let" if language == Language::Script => {
            let value = after.split_once('=')?.1.trim_start();
            let is_function = value.starts_with(['(', '<']) || value.starts_with("async");
            is_function.then_some(false)?
        }
        _ if language == Language::Script
            && (keyword.is_empty() || MODIFIERS.contains(&keyword))
            && before.trim_end().ends_with(keyword) =>
        {
            let end = after_brackets(&after[after.find('(').filter(|at| *at == 0)?..])?;
            end.trim_start().starts_with([':', '{']).then_some(false)?
        }
        _ => return None,
    };
    let (takes, returns) = if is_type {
        let block: Vec<_> = after.lines().take(BLOCK).collect();
        let block = block.join("\n");
        let takes = if language == Language::Python {
            constructor(&block)
        } else {
            block
        };
        (takes, "")
    } else {
        let text = &after[after.find('(')?..];
        let rest = after_brackets(text)?;
        let line = rest.lines().next().unwrap_or_default();
        (text[..text.len() - rest.len()].to_owned(), line)
    };
    if owner.is_empty() {
        outer(source, start, before).clone_into(&mut owner);
    }
    let line = source[..start].matches('\n').count() + 1;
    Some(Declaration {
        language,
        name: name.to_owned(),
        path: path.to_owned(),
        spot: Spot {
            line: u32::try_from(line).ok()?,
            column: u32::try_from(before.chars().count() + 1).ok()?,
        },
        is_type,
        owner,
        takes,
        returns: returns.to_owned(),
    })
}

/// Returns the parameters of a class in Python: those of `__init__`, or else its fields, which a
/// dataclass takes.
fn constructor(block: &str) -> String {
    let mut lines = block.split_inclusive('\n');
    let header = lines.next().unwrap_or_default().len();
    let is_inside = |line: &&str| line.trim().is_empty() || line.starts_with([' ', '\t']);
    let length: usize = lines.take_while(is_inside).map(str::len).sum();
    let body = &block[header..header + length];
    if let Some((_, after)) = body.split_once("def __init__")
        && let Some(rest) = after_brackets(after)
    {
        return after[..after.len() - rest.len()].to_owned();
    }
    let is_field = |line: &&str| {
        let name = line.split_once(':').map_or("", |(name, _)| name.trim());
        !name.is_empty() && name.chars().all(is_word)
    };
    body.lines().filter(is_field).collect::<Vec<_>>().join("\n")
}

/// Returns the line that starts the block around a line.
fn outer<'a>(source: &'a str, start: usize, line: &str) -> &'a str {
    let depth = |line: &str| line.len() - line.trim_start().len();
    let own = depth(line);
    let mut lines = source[..start].lines().rev();
    let is_outer = |other: &&str| !other.trim().is_empty() && depth(other) < own;
    lines.find(is_outer).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::constructor;

    #[test]
    fn a_class_takes_what_its_constructor_or_its_fields_say() {
        let class = "(Base):\n    \"\"\"Reads bytes.\"\"\"\n    width: str\n\n    def area(self, x: \
                     bytes) -> int:\n        return 1\n\nclass Other:\n    height: int\n";
        assert_eq!(constructor(class), "    width: str");
        let class = class.replace("def area", "def __init__");
        assert_eq!(constructor(&class), "(self, x: bytes)");
    }
}
