//! Asks Git what a branch changed.

use std::{
    collections::HashMap,
    io::{Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::config::base_from_environment;

/// Where a branch starts if nothing says it.
const DEFAULT_BRANCHES: &[&str] = &[
    "origin/HEAD",
    "origin/main",
    "origin/master",
    "main",
    "master",
];
const SUBMODULE: &str = "160000";

/// The commit that a branch starts from, and the repository.
pub(super) struct Base<'a> {
    root: &'a Path,
    commit: String,
}

/// A file that differs from the base.
pub(super) struct Entry {
    /// The path from the root of the repository.
    pub(super) path: PathBuf,
    /// The name that Git gives to the old contents.
    old: Option<String>,
}

impl<'a> Base<'a> {
    /// Finds where the branch leaves another one: `given`, the target of a pull request, or the
    /// default branch.
    pub(super) fn find(root: &'a Path, given: Option<&str>) -> Result<Self, String> {
        let common = |other: &str| git(root, &["merge-base", "HEAD", other]);
        let found = |commit: String| Self {
            root,
            commit: commit.trim().to_owned(),
        };
        if let Some(given) = given {
            return common(given).map(found).ok_or_else(|| {
                format!(
                    "Git finds no common commit of `{given}` and this branch. {}",
                    remedy(root)
                )
            });
        }
        let target = base_from_environment();
        let mut others = target.as_deref().into_iter().chain(
            DEFAULT_BRANCHES
                .iter()
                .copied()
                .filter(|_| target.is_none()),
        );
        others
            .find_map(common)
            .map(found)
            .ok_or_else(|| format!("nothing says where this branch starts. {}", remedy(root)))
    }

    /// Lists what differs from the base, whether it is committed or not.
    pub(super) fn entries(&self) -> Option<Vec<Entry>> {
        let options = [
            "diff",
            "--raw",
            "-z",
            "--no-abbrev",
            "--no-renames",
            "--no-ext-diff",
        ];
        let changed = git(self.root, &[&options[..], &[&self.commit]].concat())?;
        let mut entries = Vec::new();
        let mut parts = changed.split('\0');
        while let (Some(facts), Some(path)) = (parts.next(), parts.next()) {
            let mut facts = facts.trim_start_matches(':').split(' ');
            let (Some(mode), _, Some(old)) = (facts.next(), facts.next(), facts.next()) else {
                continue;
            };
            if mode != SUBMODULE {
                entries.push(Entry {
                    path: path.into(),
                    old: (mode != "000000").then(|| old.to_owned()),
                });
            }
        }
        let options = ["ls-files", "--others", "--exclude-standard", "-z"];
        let untracked = git(self.root, &options)?;
        let untracked = untracked.split('\0').filter(|path| !path.is_empty());
        entries.extend(untracked.map(|path| Entry {
            path: path.into(),
            old: None,
        }));
        Some(entries)
    }

    /// Reads the old contents of some files, in the same order.
    pub(super) fn read(&self, entries: &[Entry]) -> Option<Vec<Option<Vec<u8>>>> {
        let mut wanted = tempfile::tempfile().ok()?;
        for old in entries.iter().filter_map(|entry| entry.old.as_ref()) {
            writeln!(wanted, "{old}").ok()?;
        }
        wanted.rewind().ok()?;
        let output = command(self.root)
            .args(["cat-file", "--batch"])
            .stdin(wanted)
            .output()
            .ok()?;
        let mut texts = HashMap::new();
        let mut rest = output.stdout.as_slice();
        while let Some(end) = memchr::memchr(b'\n', rest) {
            let header = std::str::from_utf8(&rest[..end]).ok()?;
            rest = &rest[end + 1..];
            let mut facts = header.split(' ');
            let (name, size) = (facts.next()?, facts.next_back()?);
            let Ok(size) = size.parse::<usize>() else {
                continue;
            };
            texts.insert(name.to_owned(), rest.get(..size)?);
            rest = rest.get(size + 1..)?;
        }
        let texts = entries.iter().map(|entry| {
            let text = texts.get(entry.old.as_ref()?);
            text.map(|text| text.to_vec())
        });
        Some(texts.collect())
    }

    /// The messages of the commits since the base.
    pub(super) fn messages(&self) -> String {
        let range = format!("{}..HEAD", self.commit);
        git(self.root, &["log", "--format=%B", &range]).unwrap_or_default()
    }
}

fn remedy(root: &Path) -> &'static str {
    let is_shallow = git(root, &["rev-parse", "--is-shallow-repository"]);
    if is_shallow.is_some_and(|answer| answer.trim() == "true") {
        "This clone has only the last commits. Fetch the others, with `fetch-depth: 0` in \
         `actions/checkout` or `git fetch --unshallow`."
    } else {
        "Name a branch or commit with `--base`, such as `--base origin/main`."
    }
}

fn command(root: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stderr(Stdio::null());
    command
}

fn git(root: &Path, arguments: &[&str]) -> Option<String> {
    let output = command(root).args(arguments).output().ok()?;
    let text = output.status.success().then_some(output.stdout)?;
    Some(String::from_utf8_lossy(&text).into_owned())
}
