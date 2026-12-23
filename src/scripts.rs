//! Runs the programs that a project checks itself with.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek},
    path::{Component, Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use ignore::WalkBuilder;
use xfmt_lint::{Rule, Spot};

use crate::{
    Report,
    check::{Check, Kind},
    config::{self, Config},
    file::Line,
};

const TIME_LIMIT: Duration = Duration::from_secs(60);
const LONGEST_OUTPUT: u64 = 1 << 20;
/// How much to print of an output that names no places.
const MOST_LINES: usize = 20;

type Found = BTreeMap<PathBuf, Vec<Line>>;

/// Adds what the project's own checks find outside the files themselves. Without `runs_scripts`
/// that is only which checks have no file.
pub(crate) fn check(report: &mut Report, config: &Config, runs_scripts: bool) {
    let mut found = Found::default();
    if config.is_whole() {
        note_stale(&mut found, config);
    }
    if runs_scripts && let Some(root) = config.root() {
        run(report, &mut found, config, root);
    }
    add(report, found);
}

/// Runs the scripts of the project at once, after its files are formatted. A run on some files
/// only starts those whose paths match one of them, and only reports what is wrong in them.
fn run(report: &mut Report, found: &mut Found, config: &Config, root: &Path) {
    let is_whole = config.is_whole();
    let scripts = config
        .checks()
        .iter()
        .filter_map(|check| match &check.kind {
            Kind::Script(words) if is_whole || check.has_file() => Some((&**check, words)),
            _ => None,
        });
    let results: Vec<_> = thread::scope(|scope| {
        let threads: Vec<_> = scripts
            .map(|(check, words)| (check, scope.spawn(move || start(words, root, TIME_LIMIT))))
            .collect();
        let results = threads.into_iter().map(|(check, thread)| {
            let result = thread.join();
            let stopped = |_| Err("xfmt stopped while it ran the script.".to_owned());
            (check, result.unwrap_or_else(stopped))
        });
        results.collect()
    });
    for (check, result) in results {
        match result {
            Ok(None) => {}
            Ok(Some(output)) => read(found, config, root, check, &output),
            Err(problem) => {
                let file = root.join(config::FILE_NAME);
                let error = format!("{}: `{}`: {problem}", file.display(), check.name);
                report.errors.push(error);
            }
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
            lines.sort_by_key(|line| (line.rule != "format", line.spot));
        }
    }
    report.lines.extend(found);
}

/// Finds checks for files that the project doesn't have.
fn note_stale(found: &mut Found, config: &Config) {
    let checks = config.checks().iter();
    for check in checks.filter(|check| check.paths.is_some() && !check.has_file()) {
        let files = match check.kind {
            Kind::Script(_) if has_unread_file(check, config) => continue,
            Kind::Script(_) => "no file",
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

fn read(found: &mut Found, config: &Config, root: &Path, check: &Check, output: &str) {
    let places: Vec<_> = output
        .lines()
        .filter_map(|line| read_place(root, line))
        .collect();
    let line = |spot, message: String| Line {
        spot,
        rule: check.name.clone().into(),
        message: message.into(),
    };
    if places.is_empty() {
        let settings = Path::new(config::FILE_NAME);
        let shown = config.shown(settings);
        let shown = shown.unwrap_or_else(|| settings.to_owned());
        let output: String = output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .take(MOST_LINES)
            .map(|line| format!("\n    {}", line.trim_end()))
            .collect();
        let line = line(check.spot, format!("{}{output}", check.message));
        found.entry(shown).or_default().push(line);
        return;
    }
    for (path, spot, message) in places {
        if check.allows(&path) || config.excludes_below(&path) {
            continue;
        }
        let Some(shown) = config.shown(&path) else {
            continue;
        };
        let message = format!("{} {message}", check.message);
        let line = line(spot, message.trim_end().to_owned());
        found.entry(shown).or_default().push(line);
    }
}

/// Reads `path:line:column message` or `path:line: message`, if there is such a file.
fn read_place<'a>(root: &Path, line: &'a str) -> Option<(PathBuf, Spot, &'a str)> {
    let colons = line.match_indices(':');
    colons.into_iter().find_map(|(at, _)| {
        let (number, rest) = read_number(&line[at + 1..])?;
        let path = Path::new(&line[..at]);
        let path = path.strip_prefix(root).unwrap_or(path);
        let parts = path.components().filter(|part| *part != Component::CurDir);
        let path: PathBuf = parts.collect();
        let is_below = path
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        if !is_below || !root.join(&path).is_file() {
            return None;
        }
        let column = rest.strip_prefix(':').and_then(read_number);
        let (column, message) = column.unwrap_or((1, rest));
        let spot = Spot {
            line: number,
            column,
        };
        Some((path, spot, message.trim_start_matches(':').trim()))
    })
}

fn read_number(text: &str) -> Option<(u32, &str)> {
    let end = text.find(|letter: char| !letter.is_ascii_digit());
    let (number, rest) = text.split_at(end.unwrap_or(text.len()));
    Some((number.parse().ok()?, rest))
}

/// Runs a program from the root, and returns what it printed if it reports a problem.
fn start(words: &[String], root: &Path, limit: Duration) -> Result<Option<String>, String> {
    let Some((name, arguments)) = words.split_first() else {
        return Ok(None);
    };
    let own = root.join(name);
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
    .current_dir(root)
    .stdin(Stdio::null())
    .stdout(stream().map_err(|error| error.to_string())?)
    .stderr(stream().map_err(|error| error.to_string())?)
    .spawn()
    .map_err(explain)?;
    let end = Instant::now() + limit;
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
            let limit = limit.as_secs();
            return Err(format!(
                "`{name}` was stopped after {limit} seconds. Make it faster, or run it on its own \
                 in CI."
            ));
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    };
    judge(name, status, &mut output)
}

fn judge(name: &str, status: ExitStatus, output: &mut File) -> Result<Option<String>, String> {
    if status.success() {
        return Ok(None);
    }
    if status.code().is_none() {
        return Err(format!("`{name}` was stopped before it finished."));
    }
    let mut bytes = Vec::new();
    output
        .rewind()
        .and_then(|()| output.take(LONGEST_OUTPUT).read_to_end(&mut bytes))
        .map_err(|error| error.to_string())?;
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_that_takes_too_long_is_stopped() {
        let words = ["sleep", "20"].map(str::to_owned);
        let begin = Instant::now();
        let result = start(&words, Path::new("."), Duration::from_millis(30));
        assert!(result.is_err_and(|problem| problem.contains("was stopped after")));
        assert!(begin.elapsed() < Duration::from_secs(5));
    }
}
