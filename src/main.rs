mod authored;
mod config;
mod file;
mod position;
mod protected;
mod whitespace;

use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, Mutex, PoisonError},
};

use clap::Parser;
use ignore::{WalkBuilder, WalkState};
use xfmt_format::Formatter;
use xfmt_syntax::{LANGUAGES, Scanner, for_path};

use crate::{
    config::Config,
    file::{Mode, Worker},
};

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
}

#[derive(Default)]
struct Report {
    lines: Vec<(PathBuf, Vec<String>)>,
    errors: Vec<String>,
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let mode = if arguments.check {
        Mode::Check
    } else {
        Mode::Write
    };
    let config = match Config::load(&arguments.paths) {
        Ok(config) => Arc::new(config),
        Err(error) => {
            eprintln!("xfmt: {error}");
            return ExitCode::from(FAILED);
        }
    };
    let mut report = run(&arguments.paths, mode, &config);
    report.lines.sort();
    report.errors.sort();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let printed = report
        .lines
        .iter()
        .flat_map(|(_, lines)| lines)
        .try_for_each(|line| writeln!(stdout, "{line}"))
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

fn run(paths: &[PathBuf], mode: Mode, config: &Arc<Config>) -> Report {
    let report = Mutex::new(Report::default());
    let scanners: Vec<Scanner> = LANGUAGES.iter().map(Scanner::new).collect();
    let Some((first, rest)) = paths.split_first() else {
        return Report::default();
    };
    let mut builder = WalkBuilder::new(first);
    for path in rest {
        builder.add(path);
    }
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let visiting = Arc::clone(config);
    builder
        .hidden(false)
        .filter_entry(move |entry| {
            let is_folder = entry.file_type().is_some_and(|kind| kind.is_dir());
            authored::should_visit(entry) && !visiting.excludes(entry.path(), is_folder)
        })
        .threads(threads);
    builder.build_parallel().run(|| {
        let mut worker = Worker::default();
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
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                return WalkState::Continue;
            }
            let path = entry.path();
            let Some((index, syntax)) = for_path(path) else {
                return WalkState::Continue;
            };
            let is_named_directly = entry.depth() == 0;
            if is_named_directly
                && (config.excludes(path, false) || authored::is_inside_skipped_folder(path))
            {
                return WalkState::Continue;
            }
            let allowed = config.allowed_rules(path);
            let formatter = formatters[index].as_mut();
            match worker.process(path, syntax, &scanners[index], formatter, &allowed, mode) {
                Ok(lines) if lines.is_empty() => {}
                Ok(lines) => lock(report).lines.push((path.to_owned(), lines)),
                Err(error) => lock(report)
                    .errors
                    .push(format!("{}: {error}", path.display())),
            }
            WalkState::Continue
        })
    });
    report.into_inner().unwrap_or_else(PoisonError::into_inner)
}

fn lock(report: &Mutex<Report>) -> std::sync::MutexGuard<'_, Report> {
    report.lock().unwrap_or_else(PoisonError::into_inner)
}
