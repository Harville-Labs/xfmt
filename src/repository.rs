use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    thread,
};

use ignore::gitignore::Gitignore;
use xfmt_lint::{Rule, Spot};
use xfmt_repo::{Breach, Found, Known, Surroundings, View};

use crate::{
    Report,
    config::{self, Config, covers},
    design,
    file::Line,
    listing::Listing,
    surroundings::{Ignores, Inside, add_unread, narrow, portable, read_imported},
};

/// Which part of a repository a run is about.
struct Scope {
    /// The repository, or `None` if nothing marks where it starts.
    root: Option<PathBuf>,
    view: View,
    /// The paths of the run, and where they are on the disk.
    targets: Vec<(PathBuf, PathBuf)>,
}

impl Scope {
    fn new(paths: &[PathBuf]) -> Self {
        let targets: Vec<_> = paths
            .iter()
            .filter_map(|path| Some((path.clone(), path.canonicalize().ok()?)))
            .collect();
        let first = targets.first().map(|(_, path)| path.as_path());
        let root = first.and_then(config::project_root);
        let mut places = targets.iter().map(|(_, path)| path);
        let view = match root {
            Some(root) if places.any(|path| root.starts_with(path)) => View::Repository,
            None if places.all(|path| path.is_dir()) => View::Folder,
            _ => View::Part,
        };
        Self {
            root: root.map(Path::to_owned),
            view,
            targets,
        }
    }

    /// The path to print for the settings of the project.
    fn settings_file(&self) -> Option<PathBuf> {
        let root = self.root.as_ref()?;
        self.targets.iter().find_map(|(given, resolved)| {
            let below = root.strip_prefix(resolved).ok()?;
            Some(given.join(below).join(config::FILE_NAME))
        })
    }

    /// Where a file of the run is on the disk, with `/` between the folders.
    fn resolve(&self, path: &Path) -> String {
        let written = path.to_str();
        let mut targets = self.targets.iter();
        let quick = targets.find_map(|(given, resolved)| {
            let below = written?.strip_prefix(given.to_str()?)?;
            let resolved = resolved.to_str()?;
            below
                .starts_with('/')
                .then(|| PathBuf::from([resolved, below].concat()))
        });
        let resolved = quick.unwrap_or_else(|| self.resolve_parts(path));
        portable(&resolved)
    }

    fn resolve_parts(&self, path: &Path) -> PathBuf {
        let mut targets = self.targets.iter();
        let resolved = targets.find_map(|(given, resolved)| {
            let below = path.strip_prefix(given).ok()?;
            Some(if below.as_os_str().is_empty() {
                resolved.clone()
            } else {
                resolved.join(below)
            })
        });
        resolved.unwrap_or_else(|| path.to_owned())
    }
}

/// Adds what is wrong between the files of the repository to what is wrong in each of them.
pub(crate) fn check(report: &mut Report, paths: &[PathBuf], config: &Config) {
    let mut known = std::mem::take(&mut report.known);
    let mut skipped = std::mem::take(&mut report.skipped);
    if known.is_empty() {
        return;
    }
    let scope = Scope::new(paths);
    let is_part = scope.view == View::Part;
    let folders = std::mem::take(&mut skipped.folders);
    let inside = Inside::list(if is_part { Vec::new() } else { folders });
    for file in &mut known {
        file.path = scope.resolve(&file.shown);
    }
    known.sort_unstable_by(|left, right| left.path.cmp(&right.path));
    known.dedup_by(|left, right| left.path == right.path);
    let sheets = std::mem::take(&mut report.sheets).into_iter();
    let mut sheets: Vec<_> = sheets
        .map(|(path, is_tailwind)| (scope.resolve(&path), is_tailwind))
        .collect();
    let asks_about_others = known.iter().any(|file| {
        let summary = &file.summary;
        !summary.links.links.is_empty()
            || !summary.imports.links.is_empty()
            || !summary.results.dropped.is_empty()
            || !summary.terraform.is_empty()
            || design::has_markup(&file.shown)
    });
    if let Some(root) = scope.root.as_ref()
        && scope.view == View::Part
        && asks_about_others
        && let Some(mut listing) = listing_of(root, report.listing.take())
    {
        design::add_unread(&listing.files, &mut sheets);
        add_unread(listing.files, &mut known);
        known.sort_unstable_by(|left, right| left.path.cmp(&right.path));
        skipped.append(&mut listing.skipped);
    }
    let styles = design::styles(sheets, &skipped.files, config, |path| scope.resolve(path));
    let root = scope.root.as_deref().map(portable).unwrap_or_default();
    let ignores = Ignores::default();
    let surroundings = Surroundings {
        is_ignored: &|path, is_folder_known| ignores.cover(Path::new(path), is_folder_known),
        narrow: &|search| narrow(&skipped.files, &inside, search),
        view: scope.view,
        styles: &styles,
        root: &root,
        architecture: &config.layers.architecture,
    };
    if let Some(root) = scope.root.as_ref()
        && scope.view == View::Part
    {
        read_imported(config, root, &mut known, &surroundings);
    }
    let Found {
        mut problems,
        breaches,
    } = thread::scope(|scope| {
        scope.spawn(|| report.lines.sort_by(|left, right| left.0.cmp(&right.0)));
        xfmt_repo::check(&known, &surroundings)
    });
    let place = |file: &Known| {
        let path = Path::new(&file.path);
        let place = scope
            .root
            .as_ref()
            .and_then(|root| path.strip_prefix(root).ok());
        place.unwrap_or(path).to_owned()
    };
    problems.retain(|problem| {
        let path = place(&known[problem.file]);
        !config.hints.settle(problem.rule, &problem.subject, &path)
    });
    let mut found = lines_by_file(config, &known, problems);
    add_breaches(&mut found, config, &known, breaches, place);
    add(report, &known, found);
    if scope.view == View::Repository
        && !config.layers.notes.is_empty()
        && let Some(root) = scope.root.as_ref()
    {
        let is_there = |globs: &Gitignore| {
            let mut read = known.iter().map(place);
            let left_out = skipped.files.iter();
            let mut left_out = left_out.filter_map(|path| config.relative(path));
            read.any(|path| covers(globs, &path, false))
                || left_out.any(|path| covers(globs, &path, false))
        };
        let stale = config.layers.stale(root, is_there);
        report
            .lines
            .extend(scope.settings_file().zip(lines_of(stale)));
    }
    if scope.view == View::Repository && !config.hints.is_empty() {
        let places: Vec<_> = known.iter().map(place).collect();
        let summaries = known.iter().map(|file| &file.summary);
        let files: Vec<_> = places.iter().map(PathBuf::as_path).zip(summaries).collect();
        let stale = config.hints.stale(&files);
        report
            .lines
            .extend(scope.settings_file().zip(lines_of(stale)));
    }
    free_later(known);
}

/// Frees a list on a thread that nothing waits for, as the end of the run frees it anyway.
fn free_later<T: Send + 'static>(list: Vec<T>) {
    thread::spawn(move || drop(list));
}

fn lines_of(stale: Vec<(Spot, String)>) -> Option<Vec<Line>> {
    let lines = stale.into_iter().map(|(spot, message)| Line {
        spot,
        rule: Rule::StaleSetting.name().into(),
        message: message.into(),
    });
    let lines: Vec<_> = lines.collect();
    (!lines.is_empty()).then_some(lines)
}

/// The files of a repository, listed again if an earlier listing is of another folder.
fn listing_of(root: &Path, earlier: Option<Listing>) -> Option<Listing> {
    earlier
        .filter(|listing| listing.root == root)
        .or_else(|| Listing::walk(root, |_, _| {}))
}

type Lines = BTreeMap<usize, Vec<Line>>;

fn lines_by_file(config: &Config, known: &[Known], problems: Vec<xfmt_repo::Problem>) -> Lines {
    let mut found = Lines::new();
    for problem in problems {
        found.entry(problem.file).or_default().push(Line {
            spot: problem.spot,
            rule: problem.rule.name().into(),
            message: problem.message.into(),
        });
    }
    for (file, lines) in &mut found {
        let allowed = config.allowed_rules(&known[*file].shown, None);
        lines.retain(|line| !allowed.iter().any(|rule| rule.name() == line.rule));
    }
    found
}

/// Adds what breaks the layers of the project, unless it allows that.
fn add_breaches(
    found: &mut Lines,
    config: &Config,
    known: &[Known],
    breaches: Vec<Breach>,
    place: impl Fn(&Known) -> PathBuf,
) {
    for breach in breaches {
        let note = &config.layers.notes[breach.layer];
        let path = place(&known[breach.file]);
        if note.allowed.iter().any(|paths| covers(paths, &path, false)) {
            continue;
        }
        found.entry(breach.file).or_default().push(Line {
            spot: breach.spot,
            rule: note.name.clone().into(),
            message: format!("{} {}", breach.message, note.message).into(),
        });
    }
}

fn add(report: &mut Report, known: &[Known], found: Lines) {
    let sorted = report.lines.len();
    for (file, mut lines) in found {
        if lines.is_empty() {
            continue;
        }
        let path = &known[file].shown;
        let after = report.lines[..sorted].partition_point(|(other, _)| other <= path);
        let last = report.lines[..after].last_mut();
        if let Some((_, others)) = last.filter(|(other, _)| other == path) {
            others.append(&mut lines);
            others.sort_by_key(|line| (line.rule != crate::file::FORMAT, line.spot));
        } else {
            lines.sort_by_key(|line| line.spot);
            report.lines.push((path.clone(), lines));
        }
    }
}
