use std::{
    collections::HashSet,
    fs::File,
    io::Read,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use aho_corasick::{AhoCorasick, MatchKind};
use ignore::{
    WalkBuilder, WalkState,
    gitignore::{Gitignore, GitignoreBuilder},
};
use memchr::memchr;
use xfmt_lint::{SCRIPTS, Summary, is_part_of_name};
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
    let (Some(names), Some(files)) = (Needles::new(&search.names), Needles::new(&search.files))
    else {
        return;
    };
    let look = |path: &Path, text: &mut Vec<u8>| {
        if read_text(path, text).is_none() {
            return;
        }
        names.find(text, stands_alone);
        if path.extension().is_none_or(|extension| extension != "md") {
            files.find(text, is_path);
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

/// Texts to look for in many files.
struct Needles<'a> {
    texts: &'a [String],
    machine: AhoCorasick,
    found: Vec<AtomicBool>,
}

impl<'a> Needles<'a> {
    fn new(texts: &'a [String]) -> Option<Self> {
        let mut builder = AhoCorasick::builder();
        builder.match_kind(MatchKind::LeftmostLongest);
        Some(Self {
            texts,
            machine: builder.build(texts).ok()?,
            found: texts.iter().map(|_| AtomicBool::new(false)).collect(),
        })
    }

    fn find(&self, text: &[u8], is_real: impl Fn(&[u8], Range<usize>) -> bool) {
        if self.texts.is_empty() {
            return;
        }
        for place in self.machine.find_iter(text) {
            if is_real(text, place.range()) {
                self.found[place.pattern().as_usize()].store(true, Ordering::Relaxed);
            }
        }
    }

    /// The texts that were in no file.
    fn missing(&self) -> Vec<String> {
        let found = self.texts.iter().zip(&self.found);
        let found: HashSet<&String> = found
            .filter(|(_, found)| found.load(Ordering::Relaxed))
            .map(|(text, _)| text)
            .collect();
        let missing = self.texts.iter().filter(|text| !found.contains(text));
        missing.cloned().collect()
    }
}

/// Whether a place in a text is a whole name.
fn stands_alone(text: &[u8], place: Range<usize>) -> bool {
    let is_part = |byte: Option<&u8>| byte.is_some_and(|&byte| is_part_of_name(byte));
    let before = place.start.checked_sub(1).and_then(|at| text.get(at));
    !is_part(before) && !is_part(text.get(place.end))
}

/// Whether a place in a text is the name of a script, with a folder or an extension.
fn is_path(text: &[u8], place: Range<usize>) -> bool {
    let has_folder = place
        .start
        .checked_sub(1)
        .is_some_and(|at| text[at] == b'/');
    let rest = &text[place.end..];
    let has_extension = SCRIPTS
        .iter()
        .any(|ending| rest.starts_with(ending.as_bytes()));
    stands_alone(text, place) && (has_folder || has_extension)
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
