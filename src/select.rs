use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

use ignore::{DirEntry, WalkBuilder};
use xfmt_format::shell::{Dialect, dialect};
use xfmt_syntax::{Syntax, for_path, shell};

use crate::{authored, config::Config, projects::Nested, protected};

const LONGEST_FIRST_LINE: usize = 128;

/// Walks the paths without the folders that a run skips and those of other projects, and notes
/// both in `nested`. `is_wanted` can narrow it further.
pub(crate) fn walker(
    paths: &[PathBuf],
    config: &Arc<Config>,
    nested: &Arc<Nested>,
    is_wanted: impl Fn(&Path) -> bool + Send + Sync + 'static,
) -> Option<WalkBuilder> {
    let (first, rest) = paths.split_first()?;
    let mut builder = WalkBuilder::new(first);
    for path in rest {
        builder.add(path);
    }
    let config = Arc::clone(config);
    let nested = Arc::clone(nested);
    builder.hidden(false).filter_entry(move |entry| {
        let is_folder = entry.file_type().is_some_and(|kind| kind.is_dir());
        if !is_wanted(entry.path()) {
            return false;
        }
        if !authored::should_visit(entry) || config.excludes(entry.path(), is_folder) {
            let is_file = entry.file_type().is_some_and(|kind| kind.is_file());
            nested.skip(entry.path(), is_file);
            return false;
        }
        !(is_folder && entry.depth() > 0 && nested.claims(entry.path(), &config))
    });
    Some(builder)
}

/// Returns the language of an entry and its index, or `None` if xfmt leaves the entry alone.
pub(crate) fn language(entry: &DirEntry, config: &Config) -> Option<(usize, &'static Syntax)> {
    if !entry.file_type().is_some_and(|kind| kind.is_file()) {
        return None;
    }
    if entry.depth() == 0 {
        return language_by_name(entry.path(), config);
    }
    authored_language(entry.path())
}

/// Returns the language of a file that was named rather than found by a walk.
pub(crate) fn language_by_name(path: &Path, config: &Config) -> Option<(usize, &'static Syntax)> {
    let is_skipped = config.excludes(path, false) || authored::is_inside_skipped_folder(path);
    authored_language(path).filter(|_| !is_skipped)
}

fn authored_language(path: &Path) -> Option<(usize, &'static Syntax)> {
    let language = for_path(path).or_else(|| names_a_shell(path).then(shell).flatten());
    language.filter(|(_, syntax)| {
        !protected::is_lockfile(path, syntax) && !authored::has_generated_name(path)
    })
}

/// Whether a file without an extension starts with a `#!` line for `sh` or Bash.
fn names_a_shell(path: &Path) -> bool {
    if path.extension().is_some() {
        return false;
    }
    let mut start = [0; LONGEST_FIRST_LINE];
    let read = File::open(path).and_then(|mut file| file.read(&mut start));
    let shell = read.ok().and_then(|length| dialect(&start[..length]));
    matches!(shell, Some(Dialect::Bash | Dialect::Posix))
}
