mod authored;
mod config;
mod endings;
mod file;
mod listing;
mod lsp;
mod position;
mod project;
mod projects;
mod protected;
mod repository;
mod select;
mod surroundings;
mod whitespace;

use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, Mutex, PoisonError},
};

use clap::Parser;
use ignore::WalkState;
use xfmt_format::Formatter;
use xfmt_lint::Spot;
use xfmt_repo::Known;
use xfmt_syntax::{LANGUAGES, Scanner};

use crate::{
    config::Config,
    endings::{Ending, Votes},
    file::{Job, Line, Mode, Worker},
    listing::Listing,
    projects::{Nested, Project, Projects},
};

const XFMT_LICENSE: &str = include_str!("../LICENSE");

const CLEAN: u8 = 0;
const FINDINGS: u8 = 1;
const FAILED: u8 = 2;

/// Format every file in place and print what still breaks the rules.
#[derive(Parser)]
#[command(version)]
struct Arguments {
    /// Files or directories to format and lint
    #[arg(default_value = ".")]
    paths: Vec<PathBuf>,
    /// Report unformatted files instead of rewriting them, for CI
    #[arg(long)]
    check: bool,
    /// Keep `// SAFETY:` comments above `unsafe` Rust code
    #[arg(long)]
    safety_comments: bool,
    /// Print the licenses of xfmt and of the code it builds on
    #[arg(long)]
    licenses: bool,
    /// Serve an editor over stdin and stdout with the Language Server Protocol
    #[arg(long, conflicts_with_all = ["paths", "check", "safety_comments"])]
    lsp: bool,
}

#[derive(Default)]
struct Report {
    lines: Vec<(PathBuf, Vec<Line>)>,
    errors: Vec<String>,
    /// Files that wait until the project's line endings are known.
    waiting: Vec<PathBuf>,
    /// What the files say about each other.
    known: Vec<Known>,
    /// The project around the paths, if it had to be looked at.
    listing: Option<Listing>,
}

impl Report {
    fn add(&mut self, other: Self) {
        self.lines.extend(other.lines);
        self.errors.extend(other.errors);
        self.known.extend(other.known);
    }
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    if arguments.licenses {
        println!(
            "{}\nThe Go formatter follows gofmt:\n\n{}",
            XFMT_LICENSE,
            xfmt_format::GO_LICENSE
        );
        return ExitCode::from(CLEAN);
    }
    if arguments.lsp {
        return lsp::serve();
    }
    let mode = if arguments.check {
        Mode::Check
    } else {
        Mode::Write
    };
    let mut projects = match Projects::of(&arguments.paths) {
        Ok(projects) => projects,
        Err(error) => {
            eprintln!("xfmt: {error}");
            return ExitCode::from(FAILED);
        }
    };
    let mut report = Report::default();
    while let Some(Project { paths, mut config }) = projects.next() {
        config.keeps_safety_comments |= arguments.safety_comments;
        let config = Arc::new(config);
        let nested = Arc::new(Nested::default());
        let mut found = run(&paths, mode, &config, &nested);
        let strays = nested.take_strays();
        if strays.is_empty() {
            repository::check(&mut found, &paths, &config, nested.take_skipped());
        } else {
            found.lines.clear();
        }
        let strays = strays.iter().map(|folder| config.stray(folder));
        let failed = nested.take_projects().into_iter();
        let failed = failed.filter_map(|folder| projects.add(folder).err());
        let errors = strays.chain(failed).map(|error| error.to_string());
        found.errors.extend(errors);
        report.add(found);
    }
    report.lines.sort_by(|left, right| left.0.cmp(&right.0));
    report.errors.sort();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let printed = report
        .lines
        .iter()
        .flat_map(|(path, lines)| lines.iter().map(move |line| (path, line)))
        .try_for_each(|(path, line)| {
            let Line {
                spot,
                rule,
                message,
            } = line;
            let (path, Spot { line, column }) = (path.display(), spot);
            writeln!(stdout, "{path}:{line}:{column} {rule}: {message}")
        })
        .and_then(|()| stdout.flush());
    for error in &report.errors {
        eprintln!("xfmt: {error}");
    }
    let closed_early = printed.is_err_and(|error| error.kind() != io::ErrorKind::BrokenPipe);
    ExitCode::from(if closed_early || !report.errors.is_empty() {
        FAILED
    } else if report.lines.is_empty() {
        CLEAN
    } else {
        FINDINGS
    })
}

fn run(paths: &[PathBuf], mode: Mode, config: &Arc<Config>, nested: &Arc<Nested>) -> Report {
    let pass = |paths: &[PathBuf], ending, votes| pass(paths, mode, config, nested, ending, votes);
    if let Some(ending) = config.line_endings {
        return pass(paths, ending, None);
    }
    if let Some((ending, listing)) = endings::around(paths) {
        let report = pass(paths, ending, None);
        return Report {
            listing: Some(listing),
            ..report
        };
    }
    let votes = Votes::default();
    let mut report = pass(paths, Ending::Lf, Some(&votes));
    if votes.winner() == Ending::Crlf {
        return pass(paths, Ending::Crlf, None);
    }
    let waiting = std::mem::take(&mut report.waiting);
    report.add(pass(&waiting, Ending::Lf, None));
    report
}

/// Goes through the files once. With `votes`, it counts how lines end, and files that may need
/// other endings wait.
fn pass(
    paths: &[PathBuf],
    mode: Mode,
    config: &Arc<Config>,
    nested: &Arc<Nested>,
    ending: Ending,
    votes: Option<&Votes>,
) -> Report {
    let report = Mutex::new(Report::default());
    let scanners: Vec<Scanner> = LANGUAGES.iter().map(Scanner::new).collect();
    let Some(mut builder) = select::walker(paths, config, nested, |_| true) else {
        return Report::default();
    };
    builder.threads(std::thread::available_parallelism().map_or(1, usize::from));
    builder.build_parallel().run(|| {
        let mut worker = Worker::of_project(config.root());
        let mut formatters: Vec<_> = LANGUAGES.iter().map(Formatter::new).collect();
        let (report, scanners) = (&report, &scanners);
        Box::new(move |entry| {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    lock(report).errors.push(error.to_string());
                    return WalkState::Continue;
                }
            };
            if nested.has_stray() {
                return WalkState::Continue;
            }
            let path = entry.path();
            let Some((index, syntax)) = select::language(&entry, config) else {
                if entry.file_type().is_some_and(|kind| kind.is_file()) {
                    nested.skip(path);
                }
                return WalkState::Continue;
            };
            let place = config.relative(path);
            let job = Job {
                path,
                place: place.as_deref().unwrap_or(path),
                syntax,
                scanner: &scanners[index],
                allowed: &config.allowed_rules(path),
                keeps_safety_comments: config.keeps_safety_comments,
                settings: config.settings(path),
                ending: Some(ending),
            };
            let result = worker.process(&job, formatters[index].as_mut(), mode, votes);
            let known = worker.summary.take().map(|summary| Known {
                path: String::new(),
                shown: path.to_owned(),
                summary,
                is_checked: true,
                is_read: true,
            });
            let mut report = lock(report);
            match result {
                Ok(None) => report.waiting.push(path.to_owned()),
                Ok(Some(lines)) => {
                    match known {
                        Some(known) => report.known.push(known),
                        None => nested.skip(path),
                    }
                    if !lines.is_empty() {
                        report.lines.push((path.to_owned(), lines));
                    }
                }
                Err(error) => report.errors.push(format!("{}: {error}", path.display())),
            }
            WalkState::Continue
        })
    });
    report.into_inner().unwrap_or_else(PoisonError::into_inner)
}

fn lock(report: &Mutex<Report>) -> std::sync::MutexGuard<'_, Report> {
    report.lock().unwrap_or_else(PoisonError::into_inner)
}
