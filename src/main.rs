mod authored;
mod causes;
mod check;
mod config;
mod design;
mod endings;
mod file;
mod guard;
mod listing;
mod lsp;
mod needles;
mod output;
mod places;
mod position;
mod print;
mod project;
mod projects;
mod protected;
mod readable;
mod repository;
mod scripts;
mod select;
mod surroundings;
mod whitespace;

use std::{
    io,
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, Mutex, PoisonError},
};

use clap::Parser;
use ignore::WalkState;
use memchr::memmem;
use xfmt_format::Formatter;
use xfmt_lint::Rule;
use xfmt_repo::Known;
use xfmt_syntax::{LANGUAGES, Scanner};

use crate::{
    config::Config,
    endings::{Ending, Votes},
    file::{Job, Line, Mode, Worker},
    listing::Listing,
    output::Output,
    projects::{Nested, Project, Projects},
    surroundings::Skipped,
};

const XFMT_LICENSE: &str = include_str!("../LICENSE");

const CLEAN: u8 = 0;
const FINDINGS: u8 = 1;
const FAILED: u8 = 2;
/// How many files a thread keeps to itself, to not wait for the others after each one.
const SHARE: usize = 32;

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
    /// Report only this rule or custom check, and change nothing. Repeat it for more
    #[arg(long, value_name = "NAME", conflicts_with = "no_scripts")]
    only: Vec<String>,
    /// Leave out this custom check, because another job of your CI runs it. Repeat it for more
    #[arg(long, value_name = "NAME", conflicts_with = "only")]
    skip: Vec<String>,
    /// Report checks that got weaker since this branch or commit, such as `origin/main`
    #[arg(long, value_name = "COMMIT")]
    base: Option<String>,
    /// Don't run the commands that `xfmt.toml` lists as checks, for code you don't trust
    #[arg(long)]
    no_scripts: bool,
    /// Print each error of a type checker, even if many have one cause
    #[arg(long)]
    no_groups: bool,
    /// How to print the findings. Without it, a terminal gets `human`, and the rest `plain`
    #[arg(long, value_name = "STYLE")]
    output: Option<Output>,
    /// Print the licenses of xfmt and of the code it builds on
    #[arg(long)]
    licenses: bool,
    /// Serve an editor over stdin and stdout with the Language Server Protocol
    #[arg(long, conflicts_with_all = ["paths", "check", "safety_comments", "no_scripts", "no_groups", "only", "skip", "base", "output"])]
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
    /// What the run didn't read, apart from what it didn't even look into.
    skipped: Skipped,
    /// The CSS files, and whether each one names Tailwind.
    sheets: Vec<(PathBuf, bool)>,
    /// The project around the paths, if it had to be looked at.
    listing: Option<Listing>,
}

impl Report {
    fn take_from(&mut self, other: &mut Self) {
        self.lines.append(&mut other.lines);
        self.errors.append(&mut other.errors);
        self.waiting.append(&mut other.waiting);
        self.known.append(&mut other.known);
        self.sheets.append(&mut other.sheets);
        self.skipped.append(&mut other.skipped);
    }
}

impl Report {
    fn keep(&mut self, is_wanted: &dyn Fn(&str) -> bool) {
        for (_, lines) in &mut self.lines {
            lines.retain(|line| is_wanted(&line.rule));
        }
        self.lines.retain(|(_, lines)| !lines.is_empty());
    }

    /// Adds findings to those that the run already has for the same file.
    fn add(&mut self, path: PathBuf, mut lines: Vec<Line>) {
        let known = self.lines.iter_mut().find(|(other, _)| *other == path);
        if let Some((_, known)) = known {
            known.append(&mut lines);
            known.sort_by_key(|line| (line.rule != file::FORMAT, line.spot));
        } else {
            self.lines.push((path, lines));
        }
    }
}

/// What one thread found and hasn't added to the whole yet.
struct Share<'a> {
    report: Report,
    whole: &'a Mutex<Report>,
}

impl Share<'_> {
    /// Moves everything to the whole. The room that it took is used again.
    fn hand_over(&mut self) {
        let mut whole = self.whole.lock().unwrap_or_else(PoisonError::into_inner);
        whole.take_from(&mut self.report);
    }
}

impl Drop for Share<'_> {
    fn drop(&mut self) {
        self.hand_over();
    }
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    if arguments.licenses {
        println!(
            "{}\nThe Go formatter follows gofmt:\n\n{}\n\
            The Swift formatter follows swift-format:\n\n{}",
            XFMT_LICENSE,
            xfmt_format::GO_LICENSE,
            xfmt_format::SWIFT_LICENSE
        );
        return ExitCode::from(CLEAN);
    }
    if arguments.lsp {
        return lsp::serve();
    }
    let mode = if arguments.check || !arguments.only.is_empty() {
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
    let mut unknown = arguments.only.clone();
    unknown.retain(|name| name != file::FORMAT && Rule::from_name(name).is_none());
    unknown.extend_from_slice(&arguments.skip);
    let is_wanted = |name: &str| {
        let is_name = |other: &String| other == name;
        let only = &arguments.only;
        !arguments.skip.iter().any(is_name) && (only.is_empty() || only.iter().any(is_name))
    };
    while let Some(project) = projects.next() {
        let Project {
            paths,
            mut config,
            is_named,
        } = project;
        config.keeps_safety_comments |= arguments.safety_comments;
        unknown.retain(|name| !config.has_check(name));
        let config = Arc::new(config);
        let nested = Arc::new(Nested::default());
        let mut found = run(&paths, mode, &config, &nested);
        let strays = nested.take_strays();
        if strays.is_empty() {
            found.skipped.append(&mut nested.take_skipped());
            let base = arguments.base.as_deref();
            let compares = config.guards_checks || base.is_some();
            if is_named && compares && is_wanted(Rule::WeakenedCheck.name()) {
                guard::check(&mut found, &config, base);
            }
            repository::check(&mut found, &paths, &config);
            let runs_scripts = is_named && !arguments.no_scripts;
            if runs_scripts && mode == Mode::Write {
                scripts::fix(&mut found, &config, &is_wanted);
            }
            scripts::check(
                &mut found,
                &config,
                runs_scripts,
                !arguments.no_groups,
                &is_wanted,
            );
        } else {
            found.lines.clear();
        }
        let strays = strays.iter().map(|folder| config.stray(folder));
        let failed = nested.take_projects().into_iter();
        let failed = failed.filter_map(|folder| projects.add(folder).err());
        let errors = strays.chain(failed).map(|error| error.to_string());
        found.errors.extend(errors);
        report.take_from(&mut found);
    }
    report.keep(&is_wanted);
    let unknown = unknown
        .iter()
        .map(|name| format!("`xfmt.toml` has no check `{name}`. Correct `--only` or `--skip`."));
    report.errors.extend(unknown);
    report.lines.sort_by(|left, right| left.0.cmp(&right.0));
    report.errors.sort();
    let mut stdout = io::stdout().lock();
    let output = arguments.output.unwrap_or_else(Output::for_reader);
    let printed = output.print(&report.lines, &mut stdout);
    for error in &report.errors {
        eprintln!("xfmt: {error}");
    }
    let closed_early = printed.is_err_and(|error| error.kind() != io::ErrorKind::BrokenPipe);
    let code = if closed_early || !report.errors.is_empty() {
        FAILED
    } else if report.lines.is_empty() {
        CLEAN
    } else {
        FINDINGS
    };
    std::process::exit(code.into())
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
    report.take_from(&mut pass(&waiting, Ending::Lf, None));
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
        let mut worker = Worker::of_project(config);
        let mut formatters: Vec<_> = LANGUAGES.iter().map(Formatter::new).collect();
        let scanners = &scanners;
        let mut share = Share {
            report: Report::default(),
            whole: &report,
        };
        Box::new(move |entry| {
            if share.report.known.len() == SHARE {
                share.hand_over();
            }
            let report = &mut share.report;
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    report.errors.push(error.to_string());
                    return WalkState::Continue;
                }
            };
            if nested.has_stray() {
                return WalkState::Continue;
            }
            let path = entry.path();
            let Some((index, syntax)) = select::language(&entry, config) else {
                if entry.file_type().is_some_and(|kind| kind.is_file()) {
                    config.checks_of(path, None);
                    report.skipped.add(path, true);
                }
                return WalkState::Continue;
            };
            let place = config.relative(path);
            let job = Job {
                path,
                place: place.as_deref().unwrap_or(path),
                syntax,
                scanner: &scanners[index],
                allowed: &config.allowed_rules(path, Some(syntax)),
                checks: &config.checks_of(path, Some(syntax)),
                keeps_safety_comments: config.keeps_safety_comments,
                settings: config.settings(path, Some(syntax)),
                ending: Some(ending),
            };
            let result = worker.process(&job, formatters[index].as_mut(), mode, votes);
            if syntax.name == "CSS" {
                let names_tailwind = memmem::find(&worker.source, b"tailwindcss").is_some();
                report.sheets.push((path.to_owned(), names_tailwind));
            }
            let known = worker.summary.take().map(|summary| Known {
                path: String::new(),
                shown: path.to_owned(),
                summary,
                is_checked: true,
                is_read: true,
            });
            match result {
                Ok(None) => report.waiting.push(path.to_owned()),
                Ok(Some(lines)) => {
                    match known {
                        Some(known) => report.known.push(known),
                        None => report.skipped.add(path, true),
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
