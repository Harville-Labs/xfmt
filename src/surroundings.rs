use std::{
    collections::HashSet,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use ignore::{
    WalkBuilder, WalkState,
    gitignore::{Gitignore, GitignoreBuilder},
};
use memchr::memchr;
use xfmt_lint::{Summary, file_stems, name_hash, names_in};
use xfmt_repo::{Cache, Known, Search, Surroundings, in_parallel};
use xfmt_syntax::{LANGUAGES, Scanner};

use crate::{authored, file::Worker};

const LARGEST_TEXT: u64 = 2_000_000;
/// Lists of packages that a tool writes. They name everything, and use nothing.
const LOCKS: &[&str] = &[".lock", "-lock.json", "-lock.yaml", ".sum", ".lockb"];

/// Common files that can't name code in another language, or that have no text.
const SILENT: &[&str] = &[
    ".avif", ".css", ".csv", ".gif", ".gz", ".ico", ".icns", ".jpeg", ".jpg", ".less", ".md",
    ".mov", ".mp3", ".mp4", ".otf", ".pdf", ".png", ".scss", ".sql", ".svg", ".tsv", ".ttf",
    ".wasm", ".webp", ".woff", ".woff2", ".zip",
];
const PROBE: usize = 1024;

/// The path with `/` between its folders.
pub(crate) fn portable(path: &Path) -> String {
    let path = path.to_string_lossy();
    if std::path::MAIN_SEPARATOR == '/' {
        path.into_owned()
    } else {
        path.trim_start_matches(r"\\?\").replace('\\', "/")
    }
}

/// Adds the files of a repository that a run on a part of it left out, without what is in them.
pub(crate) fn add_unread(files: Vec<(PathBuf, usize)>, known: &mut Vec<Known>) {
    let here = std::env::current_dir().and_then(|here| here.canonicalize());
    let here = here.unwrap_or_default();
    let named: HashSet<String> = known.iter().map(|file| file.path.clone()).collect();
    let rest = files.into_iter().filter_map(|(file, language)| {
        let path = portable(&file);
        let shown = file.strip_prefix(&here).unwrap_or(&file).to_owned();
        (!named.contains(&path)).then(|| Known {
            path,
            shown,
            summary: Summary {
                language: LANGUAGES[language].name,
                ..Summary::default()
            },
            is_checked: false,
            is_read: false,
        })
    });
    known.extend(rest);
}

/// Reads the files that the imports of a run on a part of a repository lead to.
pub(crate) fn read_imported(root: &Path, known: &mut Vec<Known>, surroundings: &Surroundings) {
    loop {
        let missing = xfmt_repo::unread(known, surroundings);
        if missing.is_empty() {
            return;
        }
        let read = in_parallel(missing.len(), |range| {
            let mut worker = Worker::default();
            let sum_up = |&file: &usize| {
                let Known { path, summary, .. } = &known[file];
                let mut languages = LANGUAGES.iter();
                let syntax = languages.find(|syntax| syntax.name == summary.language)?;
                let path = Path::new(path);
                let place = path.strip_prefix(root).unwrap_or(path);
                worker.sum_up(path, place, syntax, &Scanner::new(syntax))
            };
            missing[range].iter().map(sum_up).collect::<Vec<_>>()
        });
        for (&file, summary) in missing.iter().zip(read.into_iter().flatten()) {
            known[file].is_read = true;
            match summary {
                Some(summary) => known[file].summary = summary,
                None => known[file].path.clear(),
            }
        }
        known.retain(|file| !file.path.is_empty());
    }
}

/// Removes the names and files from a search that the files in some places mention.
pub(crate) fn narrow(places: &[PathBuf], search: &mut Search) {
    let (names, files) = (Needles::new(&search.names), Needles::new(&search.files));
    let look = |path: &Path, text: &mut Vec<u8>| {
        if read_text(path, text).is_none() {
            return;
        }
        names.find(names_in(text));
        if path.extension().is_none_or(|extension| extension != "md") {
            files.find(file_stems(text));
        }
    };
    let (folders, single): (Vec<_>, Vec<_>) = places.iter().partition(|place| place.is_dir());
    let look_inside = || {
        let Some((first, rest)) = folders.split_first() else {
            return;
        };
        let mut builder = WalkBuilder::new(first);
        for folder in rest {
            builder.add(folder);
        }
        builder.hidden(false).threads(threads());
        builder.filter_entry(|entry| {
            let name = entry.file_name();
            name != ".git" && name != "node_modules"
        });
        builder.build_parallel().run(|| {
            let mut text = Vec::new();
            Box::new(move |entry| {
                if let Ok(entry) = entry
                    && entry.file_type().is_some_and(|kind| kind.is_file())
                {
                    look(entry.path(), &mut text);
                }
                WalkState::Continue
            })
        });
    };
    thread::scope(|scope| {
        if !folders.is_empty() {
            scope.spawn(look_inside);
        }
        in_parallel(single.len(), |range| {
            let mut text = Vec::new();
            for path in &single[range] {
                look(path, &mut text);
            }
        });
    });
    search.names = names.missing();
    search.files = files.missing();
}

/// Texts to look for in many files, by their hashes.
struct Needles<'a> {
    texts: &'a [String],
    hashes: Vec<u32>,
    found: Vec<AtomicBool>,
}

impl<'a> Needles<'a> {
    fn new(texts: &'a [String]) -> Self {
        let hashes = texts.iter().map(|text| name_hash(text.as_bytes()));
        let mut hashes: Vec<_> = hashes.collect();
        hashes.sort_unstable();
        Self {
            texts,
            found: hashes.iter().map(|_| AtomicBool::new(false)).collect(),
            hashes,
        }
    }

    fn find<'t>(&self, words: impl Iterator<Item = &'t [u8]>) {
        if self.texts.is_empty() {
            return;
        }
        for word in words {
            if let Some(found) = self.of(word) {
                found.store(true, Ordering::Relaxed);
            }
        }
    }

    fn of(&self, word: &[u8]) -> Option<&AtomicBool> {
        let hash = name_hash(word);
        let first = self.hashes.partition_point(|&other| other < hash);
        (self.hashes.get(first) == Some(&hash)).then(|| &self.found[first])
    }

    /// The texts that were in no file.
    fn missing(&self) -> Vec<String> {
        let is_missing = |text: &&String| {
            let found = self.of(text.as_bytes());
            found.is_none_or(|found| !found.load(Ordering::Relaxed))
        };
        self.texts.iter().filter(is_missing).cloned().collect()
    }
}

/// Reads a file into `text`, or returns `None` if it can't mention code.
fn read_text(path: &Path, text: &mut Vec<u8>) -> Option<()> {
    let name = path.file_name()?.to_string_lossy();
    if LOCKS
        .iter()
        .chain(SILENT)
        .any(|ending| name.ends_with(ending))
    {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    if size > LARGEST_TEXT {
        return None;
    }
    text.clear();
    text.reserve(usize::try_from(size).ok()? + 1);
    file.read_to_end(text).ok()?;
    let start = &text[..text.len().min(PROBE)];
    memchr(0, start).is_none().then_some(())
}

/// What the `.gitignore` files of a repository say. Each one is read once.
#[derive(Default)]
pub(crate) struct Ignores {
    files: Cache<Option<Arc<Gitignore>>>,
}

impl Ignores {
    /// Whether Git ignores a path that may not exist. With `is_folder_known`, the folder that it
    /// would be in has files that Git doesn't ignore.
    pub(crate) fn cover(&self, path: &Path, is_folder_known: bool) -> bool {
        let covers = |ignored: &Gitignore, is_folder| {
            if is_folder_known {
                ignored.matched(path, is_folder).is_ignore()
            } else {
                ignored
                    .matched_path_or_any_parents(path, is_folder)
                    .is_ignore()
            }
        };
        authored::has_generated_name(path)
            || path.ancestors().skip(1).any(|folder| {
                self.in_folder(folder)
                    .is_some_and(|ignored| covers(&ignored, false) || covers(&ignored, true))
            })
    }

    fn in_folder(&self, folder: &Path) -> Option<Arc<Gitignore>> {
        self.files.get(&portable(folder), || {
            let file = folder.join(".gitignore");
            if !file.is_file() {
                return None;
            }
            let mut builder = GitignoreBuilder::new(folder);
            builder.add(file);
            builder.build().ok().map(Arc::new)
        })
    }
}

fn threads() -> usize {
    thread::available_parallelism().map_or(1, usize::from)
}
