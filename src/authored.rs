use std::{ffi::OsStr, fs, path::Path};

use ignore::DirEntry;
use memchr::memmem;

const SKIPPED_FOLDERS: &[&str] = &[
    ".git",
    "migrations",
    "node_modules",
    "vendor",
    "third_party",
];
const GENERATED_MARKERS: &[&str] = &["DO NOT EDIT", "@generated"];

pub(crate) fn should_visit(entry: &DirEntry) -> bool {
    let is_folder = entry.file_type().is_some_and(|kind| kind.is_dir());
    entry.depth() == 0 || !(is_folder && is_skipped_folder(entry.file_name()))
}

pub(crate) fn is_inside_skipped_folder(file: &Path) -> bool {
    let resolved = fs::canonicalize(file).unwrap_or_else(|_| file.to_owned());
    let repository = resolved
        .ancestors()
        .find(|folder| folder.join(".git").exists());
    let path = repository
        .and_then(|repository| resolved.strip_prefix(repository).ok())
        .unwrap_or(file);
    path.parent()
        .is_some_and(|folder| folder.iter().any(is_skipped_folder))
}

fn is_skipped_folder(name: &OsStr) -> bool {
    name.to_str()
        .is_some_and(|name| SKIPPED_FOLDERS.contains(&name))
}

pub(crate) fn is_generated(start_of_file: &[u8]) -> bool {
    start_of_file
        .split(|&byte| byte == b'\n')
        .take(5)
        .any(|line| {
            GENERATED_MARKERS
                .iter()
                .any(|marker| memmem::find(line, marker.as_bytes()).is_some())
        })
}
