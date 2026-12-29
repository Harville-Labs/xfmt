use std::{ffi::OsStr, fs, path::Path};

use ignore::DirEntry;
use memchr::memmem;

const SKIPPED_FOLDERS: &[&str] = &[
    ".angular",
    ".astro",
    ".aws-sam",
    ".build",
    ".direnv",
    ".docusaurus",
    ".eggs",
    ".expo",
    ".git",
    ".gradle",
    ".hg",
    ".hypothesis",
    ".idea",
    ".ipynb_checkpoints",
    ".jj",
    ".mypy_cache",
    ".netlify",
    ".next",
    ".nox",
    ".nuxt",
    ".nyc_output",
    ".output",
    ".parcel-cache",
    ".pixi",
    ".pnpm-store",
    ".pytest_cache",
    ".ruff_cache",
    ".serverless",
    ".svelte-kit",
    ".svn",
    ".terraform",
    ".terragrunt-cache",
    ".tox",
    ".turbo",
    ".venv",
    ".vercel",
    ".vite",
    ".wrangler",
    ".yarn",
    "DerivedData",
    "Pods",
    "__pycache__",
    "bower_components",
    "cdk.out",
    "dist",
    "htmlcov",
    "migrations",
    "node_modules",
    "site-packages",
    "third_party",
    "vendor",
    "venv",
];
const MARKED_FOLDERS: &[(&str, &str)] = &[("env", "pyvenv.cfg"), ("target", "CACHEDIR.TAG")];
const GENERATED_MARKERS: &[&str] = &["DO NOT EDIT", "@generated"];
const GENERATED_NAMES: &[&str] = &[".gen.", ".generated.", "_pb2.", "_pb2_grpc.", ".pb."];
const HEADER_LINES: usize = 5;

pub(crate) fn should_visit(entry: &DirEntry) -> bool {
    let is_folder = entry.file_type().is_some_and(|kind| kind.is_dir());
    entry.depth() == 0 || !(is_folder && is_skipped_folder(entry.path()))
}

pub(crate) fn is_inside_skipped_folder(file: &Path) -> bool {
    let resolved = fs::canonicalize(file).unwrap_or_else(|_| file.to_owned());
    let repository = resolved
        .ancestors()
        .find(|folder| folder.join(".git").exists());
    let (file, root) = repository.map_or((file, Path::new("")), |root| (resolved.as_path(), root));
    let folders = file.ancestors().skip(1);
    folders
        .take_while(|folder| *folder != root)
        .any(is_skipped_folder)
}

fn is_skipped_folder(folder: &Path) -> bool {
    let Some(name) = folder.file_name().and_then(OsStr::to_str) else {
        return false;
    };
    let has_marker =
        |(marked, marker): &(&str, &str)| *marked == name && folder.join(marker).exists();
    SKIPPED_FOLDERS.contains(&name) || MARKED_FOLDERS.iter().any(has_marker)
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
