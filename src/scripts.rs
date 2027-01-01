//! Runs the programs that a project checks itself with.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use ignore::WalkBuilder;
use xfmt_lint::{Rule, Spot};

use crate::{
    Report,
    causes::{self, Group},
    check::{Check, Kind, Program},
    config::{self, Config},
    file::{FORMAT, Line},
    places::{self, Place},
};

const LONGEST_OUTPUT: u64 = 1 << 20;
/// How much to print of an output that names no places.
const MOST_LINES: usize = 20;
/// How many places to name of errors with one cause.
const MOST_PLACES: usize = 3;
/// What a shell returns for a program that it can't start.
const NOT_EXECUTABLE: i32 = 126;
const NOT_FOUND: i32 = 127;

type Found = BTreeMap<PathBuf, Vec<Line>>;

/// Adds what the project's own checks find outside the files themselves. Without `runs_scripts`
/// that is only which checks have no file. It runs only the scripts that are wanted.
pub(crate) fn check(
    report: &mut Report,
    config: &Config,
    runs_scripts: bool,
    groups: bool,
    is_wanted: &dyn Fn(&str) -> bool,
) {
    let mut found = Found::default();
    if config.is_whole() {
        note_stale(&mut found, config);
    }
    if runs_scripts && let Some(root) = config.root() {
        run(report, &mut found, config, root, groups, is_wanted);
    }
    add(report, found);
}

/// Lets the tools of the project repair files, one after another because they may write the same
/// ones. What a tool can't repair is for its `run` to report.
pub(crate) fn fix(report: &mut Report, config: &Config, is_wanted: &dyn Fn(&str) -> bool) {
    let Some(root) = config.root() else {
        return;
    };
    for (check, _, fix) in started(config, is_wanted) {
        if let Some(Err(problem)) = fix.map(|program| start(program, root)) {
            fail(report, root, check, &problem);
        }
    }
}

/// The checks whose commands this run starts, with what each runs and what repairs it.
fn started<'a>(
    config: &'a Config,
    is_wanted: &'a dyn Fn(&str) -> bool,
) -> impl Iterator<Item = (&'a Check, &'a Program, Option<&'a Program>)> {
    let is_whole = config.is_whole();
    let checks = config.checks().iter();
    checks
        .filter(|check| is_wanted(&check.name))
        .filter_map(move |check| match &check.kind {
            Kind::Script { run, fix } if is_whole || check.has_file() => {
                Some((&**check, run, fix.as_ref()))
            }
            _ => None,
        })
}

fn fail(report: &mut Report, root: &Path, check: &Check, problem: &str) {
    let file = root.join(config::FILE_NAME);
    let error = format!("{}: `{}`: {problem}", file.display(), check.name);
    report.errors.push(error);
}

/// Runs the scripts of the project at once, after its files are formatted. A run on some files
/// only starts those whose paths match one of them, and only reports what is wrong in them.
fn run(
    report: &mut Report,
    found: &mut Found,
    config: &Config,
    root: &Path,
    groups: bool,
    is_wanted: &dyn Fn(&str) -> bool,
) {
    let scripts = started(config, is_wanted).map(|(check, program, _)| (check, program));
    let results: Vec<_> = thread::scope(|scope| {
        let threads: Vec<_> = scripts
            .map(|(check, program)| (check, program, scope.spawn(move || start(program, root))))
            .collect();
        let results = threads.into_iter().map(|(check, program, thread)| {
            let result = thread.join();
            let stopped = |_| Err("xfmt stopped while it ran the script.".to_owned());
            (check, program, result.unwrap_or_else(stopped))
        });
        results.collect()
    });
    for (check, program, result) in results {
        match result {
            Ok(None) => {}
            Ok(Some(output)) => {
                let places = places::read(&output, root, &root.join(&program.folder));
                if places.is_empty() {
                    note_output(found, config, check, program, &output);
                } else {
                    note_places(found, config, root, check, places, groups);
                }
            }
            Err(problem) => fail(report, root, check, &problem),
        }
    }
}

/// Adds findings to those that the run already has for the same files.
fn add(report: &mut Report, mut found: Found) {
    if found.is_empty() {
        return;
    }
    for (path, lines) in &mut report.lines {
        if let Some(mut more) = found.remove(path) {
            lines.append(&mut more);
            lines.sort_by_key(|line| (line.rule != FORMAT, line.spot));
        }
    }
    report.lines.extend(found);
}

/// Finds checks for files that the project doesn't have.
fn note_stale(found: &mut Found, config: &Config) {
    let checks = config.checks().iter();
    for check in checks.filter(|check| check.paths.is_some() && !check.has_file()) {
        let files = match check.kind {
            Kind::Script { .. } if has_unread_file(check, config) => continue,
            Kind::Script { .. } => "no file",
            Kind::Code(_) => "no file that xfmt reads",
        };
        let message = format!(
            "The paths of `{}` match {files}. Correct them, or delete the check.",
            check.name
        );
        let file = config.shown(Path::new(config::FILE_NAME));
        found
            .entry(file.unwrap_or_default())
            .or_default()
            .push(Line {
                spot: check.spot,
                rule: Rule::StaleSetting.name().into(),
                message: message.into(),
            });
    }
}

/// Whether a script is about files in folders that xfmt itself leaves out, such as `migrations`.
fn has_unread_file(check: &Check, config: &Config) -> bool {
    let Some(root) = config.root() else {
        return false;
    };
    let mut walker = WalkBuilder::new(root);
    walker
        .hidden(false)
        .filter_entry(|entry| entry.file_name() != ".git");
    walker.build().flatten().any(|entry| {
        let path = entry.path().strip_prefix(root);
        entry.file_type().is_some_and(|kind| kind.is_file())
            && path.is_ok_and(|path| check.is_about(path))
    })
}

/// Reports a check that failed without naming a place.
fn note_output(found: &mut Found, config: &Config, check: &Check, program: &Program, output: &str) {
    let settings = Path::new(config::FILE_NAME);
    let shown = config.shown(settings);
    let shown = shown.unwrap_or_else(|| settings.to_owned());
    let output: String = output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(MOST_LINES)
        .map(|line| format!("\n    {}", line.trim_end()))
        .collect();
    let message = if check.message.is_empty() {
        format!("`{}` failed.", program.name())
    } else {
        check.message.clone()
    };
    let line = line(check, check.spot, format!("{message}{output}"));
    found.entry(shown).or_default().push(line);
}

fn note_places(
    found: &mut Found,
    config: &Config,
    root: &Path,
    check: &Check,
    mut places: Vec<Place>,
    groups: bool,
) {
    places.retain(|place| {
        !config.allows_own(&check.name, &place.path) && config.shown(&place.path).is_some()
    });
    let mut add = |path: &Path, spot, message: &str| {
        let message = format!("{} {message}", check.message);
        let line = line(check, spot, message.trim().to_owned());
        let shown = config.shown(path).unwrap_or_default();
        found.entry(shown).or_default().push(line);
    };
    let (groups, places) = if groups {
        causes::group(places, root)
    } else {
        (Vec::new(), places)
    };
    for place in places {
        add(&place.path, place.spot, &place.message);
    }
    for group in &groups {
        let first = &group.errors[0];
        let declared = group.declared.as_ref();
        let cause = declared.filter(|(path, _)| {
            group.is_callee && !config.allows_own(&check.name, path) && config.shown(path).is_some()
        });
        let (path, spot) = cause.map_or((&first.path, first.spot), |(path, spot)| (path, *spot));
        add(path, spot, &explain(group, cause.is_some(), config, check));
    }
    if !groups.is_empty() {
        for lines in found.values_mut() {
            lines.sort_by_key(|line| line.spot);
        }
    }
}

/// Says how many errors a group stands for, where they are, and what the first one is.
fn explain(group: &Group, is_at_cause: bool, config: &Config, check: &Check) -> String {
    let shown = |path: &Path, spot: Spot| {
        let path = config.shown(path).unwrap_or_else(|| path.to_owned());
        format!("{}:{}:{}", path.display(), spot.line, spot.column)
    };
    let (count, name) = (group.errors.len(), &group.name);
    let first = &group.errors[0];
    let mut others = group.errors.iter();
    let start = match &group.declared {
        _ if is_at_cause => format!("{count} errors with {name}, which is declared here, at "),
        Some((path, spot)) => {
            others.next();
            format!(
                "{count} errors with {name}, declared at {}. Also at ",
                shown(path, *spot)
            )
        }
        None => {
            others.next();
            format!("{count} errors with {name}. Also at ")
        }
    };
    let left = others.len().saturating_sub(MOST_PLACES);
    let places: Vec<_> = others
        .take(MOST_PLACES)
        .map(|place| shown(&place.path, place.spot))
        .collect();
    let more = if left > 0 {
        format!(" and {left} more")
    } else {
        String::new()
    };
    format!(
        "{start}{}{more} (`xfmt --only {} --no-groups` lists all): {}",
        places.join(", "),
        check.name,
        first.text()
    )
}

fn line(check: &Check, spot: Spot, message: String) -> Line {
    Line {
        spot,
        rule: check.name.clone().into(),
        message: message.into(),
    }
}

/// Runs a program, and returns what it printed if it reports a problem.
fn start(program: &Program, root: &Path) -> Result<Option<String>, String> {
    let Some((name, arguments)) = program.words.split_first() else {
        return Ok(None);
    };
    let folder = root.join(&program.folder);
    if !folder.is_dir() {
        return Err(format!(
            "There is no folder `{}` in the repository. Correct `directory`.",
            program.folder.display()
        ));
    }
    let own = folder.join(name);
    let is_own = own.is_file();
    let explain = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound if is_own => {
            format!("`{name}` can't start, because the program in its `#!` line isn't installed.")
        }
        io::ErrorKind::NotFound if name.contains('/') => {
            format!("There is no `{name}` in the repository. Correct `run`, or add the script.")
        }
        io::ErrorKind::NotFound => {
            format!("`{name}` isn't installed. Install it, or correct `run`.")
        }
        io::ErrorKind::PermissionDenied => {
            format!("`{name}` isn't executable. Run `chmod +x {name}` and commit that.")
        }
        _ => format!(
            "`{name}` can't start: {error}. Check that its first line names a program, such as \
             `#!/bin/sh`."
        ),
    };
    let mut output = tempfile::tempfile().map_err(|error| error.to_string())?;
    let stream = || output.try_clone().map(Stdio::from);
    let mut child = Command::new(if is_own {
        own.as_path()
    } else {
        Path::new(name)
    })
    .args(arguments)
    .current_dir(&folder)
    .env("NO_COLOR", "1")
    .stdin(Stdio::null())
    .stdout(stream().map_err(|error| error.to_string())?)
    .stderr(stream().map_err(|error| error.to_string())?)
    .spawn()
    .map_err(explain)?;
    let end = Instant::now() + program.limit;
    let mut pause = Duration::from_micros(500);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if Instant::now() >= end {
            child
                .kill()
                .and_then(|()| child.wait())
                .map_err(|error| error.to_string())?;
            return Err(format!(
                "`{}` was stopped after {} seconds. Make it faster, or allow it more with \
                 `timeout`.",
                program.name(),
                program.limit.as_secs()
            ));
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    };
    judge(program, status, &mut output)
}

fn judge(
    program: &Program,
    status: ExitStatus,
    output: &mut File,
) -> Result<Option<String>, String> {
    if status.success() {
        return Ok(None);
    }
    let name = program.name();
    let Some(code) = status.code() else {
        return Err(format!("`{name}` was stopped before it finished."));
    };
    let mut bytes = Vec::new();
    output
        .rewind()
        .and_then(|()| output.take(LONGEST_OUTPUT).read_to_end(&mut bytes))
        .map_err(|error| error.to_string())?;
    let output = String::from_utf8_lossy(&bytes).into_owned();
    if program.command.is_some() && matches!(code, NOT_EXECUTABLE | NOT_FOUND) {
        let reason = output.lines().last().unwrap_or("a program is missing");
        return Err(format!(
            "`{name}` can't run: {reason}. Install the program, or correct `run`."
        ));
    }
    Ok(Some(output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_that_takes_too_long_is_stopped() {
        let program = Program {
            words: ["sleep", "20"].map(str::to_owned).to_vec(),
            command: None,
            folder: PathBuf::new(),
            limit: Duration::from_millis(30),
        };
        let begin = Instant::now();
        let result = start(&program, Path::new("."));
        assert!(result.is_err_and(|problem| problem.contains("was stopped after")));
        assert!(begin.elapsed() < Duration::from_secs(5));
    }
}
