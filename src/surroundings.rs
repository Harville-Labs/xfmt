use std::{
    collections::HashSet,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread::{self, JoinHandle},
};

use ignore::{
    WalkBuilder, WalkState,
    gitignore::{Gitignore, GitignoreBuilder},
};
use memchr::memchr;
use xfmt_lint::{Summary, file_stems, names_in};
use xfmt_repo::{Cache, Known, Search, Surroundings, Work, in_parallel};
use xfmt_syntax::{LANGUAGES, Scanner};

use crate::{authored, config::Config, file::Worker, needles::Needles};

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
const LISTING_THREADS: usize = 4;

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
pub(crate) fn read_imported(
    config: &Config,
    root: &Path,
    known: &mut Vec<Known>,
    surroundings: &Surroundings,
) {
    loop {
        let missing = xfmt_repo::unread(known, surroundings);
        if missing.is_empty() {
            return;
        }
        let read = in_parallel(missing.len(), Work::Reads, |range| {
            let mut worker = Worker::of_project(config);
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

/// Files and folders that a run left out.
#[derive(Default)]
pub(crate) struct Skipped {
    pub(crate) files: Vec<PathBuf>,
    pub(crate) folders: Vec<PathBuf>,
}

impl Skipped {
    pub(crate) fn add(&mut self, path: &Path, is_file: bool) {
        if path.ends_with(".git") {
            return;
        }
        let is_folder = !is_file && path.is_dir();
        let list = if is_folder {
            &mut self.folders
        } else {
            &mut self.files
        };
        list.push(path.to_owned());
    }

    pub(crate) fn append(&mut self, other: &mut Self) {
        self.files.append(&mut other.files);
        self.folders.append(&mut other.folders);
    }
}

/// Lists the files in skipped folders while a run does something else.
pub(crate) struct Inside(Mutex<Option<JoinHandle<Vec<PathBuf>>>>);

impl Inside {
    pub(crate) fn list(folders: Vec<PathBuf>) -> Self {
        let mut folders = folders.into_iter();
        let listing = folders.next().map(|first| {
            let mut builder = WalkBuilder::new(first);
            for folder in folders {
                builder.add(folder);
            }
            thread::spawn(move || files_in(&mut builder))
        });
        Self(Mutex::new(listing))
    }

    /// Waits for the files. It returns them once.
    fn take(&self) -> Vec<PathBuf> {
        let listing = lock(&self.0).take();
        listing
            .and_then(|listing| listing.join().ok())
            .unwrap_or_default()
    }
}

fn files_in(builder: &mut WalkBuilder) -> Vec<PathBuf> {
    let files = Mutex::new(Vec::new());
    builder.hidden(false).threads(LISTING_THREADS);
    builder.filter_entry(|entry| {
        let name = entry.file_name();
        name != ".git" && name != "node_modules"
    });
    builder.build_parallel().run(|| {
        Box::new(|entry| {
            if let Ok(entry) = entry
                && entry.file_type().is_some_and(|kind| kind.is_file())
                && !is_silent(entry.path())
            {
                lock(&files).push(entry.into_path());
            }
            WalkState::Continue
        })
    });
    files.into_inner().unwrap_or_else(PoisonError::into_inner)
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Removes the names and files from a search that skipped files mention.
pub(crate) fn narrow(skipped: &[PathBuf], inside: &Inside, search: &mut Search) {
    let (names, files) = (Needles::new(&search.names), Needles::new(&search.files));
    let mut paths = inside.take();
    let skipped = skipped.iter().filter(|path| !is_silent(path));
    paths.extend(skipped.cloned());
    in_parallel(paths.len(), Work::Reads, |range| {
        let mut text = Vec::new();
        for path in &paths[range] {
            if read_text(path, &mut text).is_some() {
                names.find(names_in(&text));
                files.find(file_stems(&text));
            }
        }
    });
    search.names = names.missing();
    search.files = files.missing();
}

/// Whether the name of a file says that it can't mention code.
fn is_silent(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    let mut endings = LOCKS.iter().chain(SILENT);
    name.is_empty() || endings.any(|ending| name.ends_with(ending.as_bytes()))
}

/// Reads a file into `text`, or returns `None` if it can't mention code.
fn read_text(path: &Path, text: &mut Vec<u8>) -> Option<()> {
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
