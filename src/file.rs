use std::{
    borrow::Cow,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    sync::Arc,
};

use memchr::memchr;
use tempfile::NamedTempFile;
use xfmt_format::{Formatter, Unformattable};
use xfmt_lint::{Finding, Linter, Message, Place, Rule, Spot, Summary, allow_safety_comments};
use xfmt_syntax::{Scanner, Span, Syntax};

use crate::{
    authored,
    check::{Check, Kind},
    config::{Config, PathSettings},
    endings::{self, Ending, Places, Votes},
    position::Positions,
    protected, whitespace,
};

/// The rule of a file that isn't formatted.
pub(crate) const FORMAT: &str = "format";

const BINARY_PROBE: usize = 1024;
const MAX_FIX_ROUNDS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Write,
    Check,
}

/// A file and how to read it.
pub(crate) struct Job<'a> {
    pub(crate) path: &'a Path,
    /// The path from the root of the repository, because rules go by the folders that a file is in.
    pub(crate) place: &'a Path,
    pub(crate) syntax: &'a Syntax,
    pub(crate) scanner: &'a Scanner,
    pub(crate) allowed: &'a [Rule],
    /// What the project itself forbids in the file.
    pub(crate) checks: &'a [&'a Arc<Check>],
    pub(crate) keeps_safety_comments: bool,
    pub(crate) settings: PathSettings,
    /// How lines have to end, or `None` to keep what the file has.
    pub(crate) ending: Option<Ending>,
}

/// What a run makes of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// xfmt doesn't touch the file, for example because it is generated.
    LeftAlone,
    Unchanged,
    Changed,
    /// Only the line endings change, to these.
    Endings(Ending),
}

/// One line to print about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) spot: Spot,
    pub(crate) rule: Cow<'static, str>,
    pub(crate) message: Message,
}

/// Something to report about the text in `Worker::source`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Note {
    pub(crate) offset: usize,
    pub(crate) rule: Cow<'static, str>,
    pub(crate) message: Message,
}

#[derive(Default)]
pub(crate) struct Worker {
    pub(crate) source: Vec<u8>,
    pub(crate) notes: Vec<Note>,
    formatted: Vec<u8>,
    spans: Vec<Span>,
    findings: Vec<Finding>,
    linter: Linter,
    /// What the rest of the run has to know about the text, if xfmt read it.
    pub(crate) summary: Option<Summary>,
}

impl Worker {
    /// Makes a worker for the project in a folder.
    pub(crate) fn of_project(config: &Config) -> Self {
        let root = config.root();
        let mut linter = root.map(Linter::of_folder).unwrap_or_default();
        linter.read_imports(!config.layers.architecture.layers.is_empty());
        Self {
            linter,
            ..Self::default()
        }
    }

    /// Returns what to print about a file, or `None` if the file has to wait until `votes` tell
    /// how the project ends its lines.
    pub(crate) fn process(
        &mut self,
        job: &Job,
        formatter: Option<&mut Formatter>,
        mode: Mode,
        votes: Option<&Votes>,
    ) -> io::Result<Option<Vec<Line>>> {
        self.source.clear();
        self.summary = None;
        let mut file = File::open(job.path)?;
        if job.syntax.name == "JSON" && protected::is_data(file.metadata()?.len(), job.syntax) {
            return Ok(Some(Vec::new()));
        }
        file.read_to_end(&mut self.source)?;
        if u32::try_from(self.source.len()).is_err() {
            return Err(io::Error::other(
                "file is over 4 GiB. Exclude it with .gitignore or .ignore.",
            ));
        }
        if let Some(votes) = votes {
            votes.add(job.syntax, Ending::of(&self.source));
            if memchr(b'\r', &self.source).is_some() {
                return Ok(None);
            }
        }
        let outcome = self.examine(job, formatter, mode);
        let mut lines = Vec::new();
        let problem = match outcome {
            Outcome::LeftAlone | Outcome::Unchanged => None,
            Outcome::Changed => Some("Not formatted.".to_owned()),
            Outcome::Endings(ending) => {
                Some(format!("The lines have to end with {}.", ending.name()))
            }
        };
        if let Some(problem) = problem {
            match mode {
                Mode::Write => replace(job.path, &self.source)?,
                Mode::Check => lines.push(Line {
                    spot: Spot { line: 1, column: 1 },
                    rule: FORMAT.into(),
                    message: format!("{problem} Run `xfmt` and commit the result.").into(),
                }),
            }
        }
        if self.notes.is_empty() {
            return Ok(Some(lines));
        }
        let mut positions = Positions::new(&self.source);
        lines.extend(self.notes.drain(..).map(|note| Line {
            spot: positions.locate(note.offset),
            rule: note.rule,
            message: note.message,
        }));
        Ok(Some(lines))
    }

    /// Lints `source` and returns whether xfmt changes it. `Mode::Write` formats and fixes it
    /// first, so that `source` and `notes` are what a run leaves behind.
    pub(crate) fn examine(
        &mut self,
        job: &Job,
        formatter: Option<&mut Formatter>,
        mode: Mode,
    ) -> Outcome {
        let own = Ending::of(&self.source);
        let mut wanted = match own {
            _ if endings::is_always_unix(job.syntax) => Ending::Lf,
            Some(own) => job.ending.unwrap_or(own),
            None => job.ending.unwrap_or(Ending::Lf),
        };
        if wanted == Ending::Lf && memchr(b'\r', &self.source).is_none() {
            return self.examine_unix(job, formatter, mode);
        }
        let original = self.source.clone();
        if !endings::make_unix(job.syntax, &mut self.source) {
            return self.examine_unix(job, formatter, mode);
        }
        self.scan(job.scanner);
        if job.settings.formats
            && endings::are_part_of_a_string(job.syntax, &self.source, &self.spans)
        {
            let own = own.unwrap_or(Ending::Lf);
            if own.write(&self.source) != original {
                self.source = original;
                self.scan(job.scanner);
                self.lint(job);
                self.notes.clear();
                self.notes.push(Note {
                    offset: 0,
                    rule: FORMAT.into(),
                    message: "Left unformatted because its lines end in different ways, and a \
                              string spans some of them."
                        .into(),
                });
                self.note_findings(job);
                return Outcome::Unchanged;
            }
            wanted = own;
        }
        let outcome = self.examine_unix(job, formatter, mode);
        let written = wanted.write(&self.source);
        let is_same = written == original;
        self.source = if mode == Mode::Check || outcome == Outcome::LeftAlone {
            original
        } else {
            written
        };
        let mut places = Places::new(&self.source);
        for note in &mut self.notes {
            note.offset = places.find(note.offset);
        }
        match outcome {
            Outcome::Unchanged if !is_same => Outcome::Endings(wanted),
            outcome => outcome,
        }
    }

    fn examine_unix(
        &mut self,
        job: &Job,
        mut formatter: Option<&mut Formatter>,
        mode: Mode,
    ) -> Outcome {
        self.notes.clear();
        if self.is_not_written_here(job.path, job.syntax) {
            return Outcome::LeftAlone;
        }
        self.scan(job.scanner);
        if !job.settings.formats {
            self.lint(job);
            self.findings
                .retain(|finding| finding.rule != Rule::UnsortedImports);
            self.note_findings(job);
            return Outcome::LeftAlone;
        }
        let is_changed = match self.format(job, formatter.as_deref_mut()) {
            Ok(is_changed) => is_changed,
            Err(problem) => {
                if !problem.is_intended() {
                    self.notes.push(Note {
                        offset: problem.offset,
                        rule: FORMAT.into(),
                        message: format!("Left unformatted because {problem}.").into(),
                    });
                }
                self.lint(job);
                self.note_findings(job);
                return Outcome::LeftAlone;
            }
        };
        if mode == Mode::Check {
            self.lint_read(job, formatter.as_deref());
            self.note_findings(job);
            return Outcome::from(is_changed);
        }
        if is_changed {
            std::mem::swap(&mut self.source, &mut self.formatted);
            self.scan(job.scanner);
        }
        self.lint(job);
        let is_fixed = has_fix(&self.findings) && self.fix(job, formatter, is_changed);
        self.note_findings(job);
        Outcome::from(is_changed || is_fixed)
    }

    /// Whether another program wrote the source, or it isn't text.
    fn is_not_written_here(&self, path: &Path, syntax: &Syntax) -> bool {
        let probe = &self.source[..self.source.len().min(BINARY_PROBE)];
        memchr(0, probe).is_some()
            || authored::is_generated(probe)
            || protected::is_encrypted(&self.source, syntax)
            || protected::is_data(self.source.len() as u64, syntax)
            || protected::is_minified(path, &self.source, syntax)
            || protected::is_yaml(path, &self.source)
    }

    /// Sums up a file that isn't part of the run.
    pub(crate) fn sum_up(
        &mut self,
        path: &Path,
        place: &Path,
        syntax: &Syntax,
        scanner: &Scanner,
    ) -> Option<Summary> {
        self.source.clear();
        let mut file = File::open(path).ok()?;
        file.read_to_end(&mut self.source).ok()?;
        endings::make_unix(syntax, &mut self.source);
        if self.is_not_written_here(path, syntax) {
            return None;
        }
        self.scan(scanner);
        self.linter.read(place, syntax, &self.source, &self.spans);
        self.linter.take_summary()
    }

    fn note_findings(&mut self, job: &Job) {
        let first = self.notes.len();
        let findings = self.findings.drain(..);
        self.notes.extend(findings.map(|finding| Note {
            offset: finding.offset,
            rule: finding.rule.name().into(),
            message: finding.message,
        }));
        if !job.checks.is_empty() {
            self.note_forbidden(job);
            self.notes[first..].sort_by_key(|note| note.offset);
        }
    }

    /// Notes what breaks the checks that the project wrote.
    fn note_forbidden(&mut self, job: &Job) {
        let forbidden = job.checks.iter().filter_map(|check| match &check.kind {
            Kind::Code(forbidden) => Some((&***check, forbidden)),
            Kind::Script { .. } => None,
        });
        let (checks, forbidden): (Vec<&Check>, Vec<_>) = forbidden.unzip();
        let mut found = Vec::new();
        let place = Place {
            path: job.place,
            syntax: job.syntax,
            source: &self.source,
            spans: &self.spans,
            summary: self.summary.as_ref(),
        };
        self.linter
            .find_forbidden(place, &forbidden, |check, offset| {
                found.push((offset, check))
            });
        found.sort_unstable();
        found.dedup();
        self.notes
            .extend(found.into_iter().map(|(offset, check)| Note {
                offset,
                rule: checks[check].name.clone().into(),
                message: checks[check].message.clone().into(),
            }));
    }

    fn lint(&mut self, job: &Job) {
        self.lint_read(job, None);
    }

    /// Lints `source`, which the formatter may have read just before.
    fn lint_read(&mut self, job: &Job, formatter: Option<&Formatter>) {
        self.linter.limits = job.settings.limits;
        self.linter.pins_by_hash = job.settings.pins_by_hash;
        self.linter.requires_types = job.settings.requires_types;
        self.linter.lint_read(
            job.place,
            job.syntax,
            &self.source,
            &self.spans,
            formatter.and_then(Formatter::parsed),
            &mut self.findings,
        );
        self.summary = self.linter.take_summary();
        self.findings
            .retain(|finding| !job.allowed.contains(&finding.rule));
        if job.keeps_safety_comments {
            allow_safety_comments(job.syntax, &self.source, &self.spans, &mut self.findings);
        }
    }

    /// Fixes and formats until nothing changes, and returns whether that made a difference. It
    /// starts from the text as the author wrote it, which `formatted` holds if formatting changed
    /// it. If the formatter can't read the result, the source stays as it was.
    fn fix(
        &mut self,
        job: &Job,
        mut formatter: Option<&mut Formatter>,
        is_formatted: bool,
    ) -> bool {
        let plain = self.source.clone();
        if is_formatted {
            std::mem::swap(&mut self.source, &mut self.formatted);
            self.scan(job.scanner);
            self.lint(job);
        }
        for _ in 0..MAX_FIX_ROUNDS {
            self.apply_fixes(job);
            if self.format(job, formatter.as_deref_mut()).is_err() {
                self.source = plain;
                self.scan(job.scanner);
                self.lint(job);
                return false;
            }
            std::mem::swap(&mut self.source, &mut self.formatted);
            self.scan(job.scanner);
            self.lint(job);
            if !has_fix(&self.findings) {
                break;
            }
        }
        self.source != plain
    }

    fn apply_fixes(&mut self, job: &Job) {
        for _ in 0..MAX_FIX_ROUNDS {
            let Some(fixed) = xfmt_lint::apply(&self.source, &self.findings) else {
                return;
            };
            self.source = fixed;
            self.scan(job.scanner);
            self.lint(job);
        }
    }

    fn scan(&mut self, scanner: &Scanner) {
        self.spans.clear();
        scanner.scan(&self.source, |span| self.spans.push(span));
    }

    /// Formats the source into `formatted` and returns whether it differs.
    fn format(
        &mut self,
        job: &Job,
        formatter: Option<&mut Formatter>,
    ) -> Result<bool, Unformattable> {
        if let Some(formatter) = formatter {
            formatter.style = job.settings.style;
            formatter.format(&self.source, &self.spans, &mut self.formatted)?;
            return Ok(self.formatted != self.source);
        }
        let cleaned = job
            .syntax
            .trims_whitespace
            .then(|| whitespace::clean(&self.source, &self.spans))
            .flatten();
        let has_changed = cleaned.is_some();
        self.formatted = cleaned.unwrap_or_default();
        Ok(has_changed)
    }
}

impl From<bool> for Outcome {
    fn from(is_changed: bool) -> Self {
        if is_changed {
            Self::Changed
        } else {
            Self::Unchanged
        }
    }
}

fn has_fix(findings: &[Finding]) -> bool {
    findings.iter().any(|finding| finding.fix.is_some())
}

fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    let target = fs::canonicalize(path)?;
    let directory = target.parent().unwrap_or(Path::new("."));
    let mut temporary = NamedTempFile::new_in(directory)?;
    temporary.write_all(contents)?;
    temporary
        .as_file()
        .set_permissions(fs::metadata(&target)?.permissions())?;
    temporary.persist(&target)?;
    Ok(())
}
