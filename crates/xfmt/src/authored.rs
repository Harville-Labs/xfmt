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
    let is_skipped = entry
        .file_name()
        .to_str()
        .is_some_and(|name| SKIPPED_FOLDERS.contains(&name));
    entry.depth() == 0 || !(is_folder && is_skipped)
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
