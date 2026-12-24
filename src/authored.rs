use std::{ffi::OsStr, fs, path::Path};

use ignore::DirEntry;
use memchr::memmem;

const SKIPPED_FOLDERS: &[&str] = &[
    ".git",
    ".terraform",
    ".terragrunt-cache",
    "migrations",
    "node_modules",
    "vendor",
    "third_party",
];
const GENERATED_MARKERS: &[&str] = &["DO NOT EDIT", "@generated"];
const GENERATED_NAMES: &[&str] = &[".gen.", ".generated.", "_pb2.", "_pb2_grpc.", ".pb."];
const HEADER_LINES: usize = 5;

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

pub(crate) fn has_generated_name(file: &Path) -> bool {
    let name = file.file_name().and_then(OsStr::to_str).unwrap_or_default();
    GENERATED_NAMES.iter().any(|part| name.contains(part))
}

pub(crate) fn is_generated(start_of_file: &[u8]) -> bool {
    let lines = start_of_file.split_inclusive(|&byte| byte == b'\n');
    let length = lines.take(HEADER_LINES).map(<[u8]>::len).sum();
    let header = &start_of_file[..length];
    let has = |header: &[u8], text: &str| memmem::find(header, text.as_bytes()).is_some();
    if GENERATED_MARKERS.iter().any(|marker| has(header, marker)) {
        return true;
    }
    let header = header.to_ascii_lowercase();
    has(&header, "generated") && has(&header, "do not edit")
}
