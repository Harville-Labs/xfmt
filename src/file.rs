use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

use memchr::memchr;
use tempfile::NamedTempFile;
use xfmt_format::{Formatter, Unformattable};
use xfmt_lint::{Finding, Linter, Rule};
use xfmt_syntax::{Scanner, Span, Syntax};

use crate::{authored, position::Positions, protected, whitespace};

const BINARY_PROBE: usize = 1024;
const MAX_FIX_ROUNDS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Write,
    Check,
}

/// A file and how to read it.
struct Job<'a> {
    path: &'a Path,
    syntax: &'a Syntax,
    scanner: &'a Scanner,
    allowed: &'a [Rule],
}

#[derive(Default)]
pub(crate) struct Worker {
    source: Vec<u8>,
    formatted: Vec<u8>,
    spans: Vec<Span>,
    findings: Vec<Finding>,
    linter: Linter,
}

impl Worker {
    pub(crate) fn process(
        &mut self,
        path: &Path,
        syntax: &Syntax,
        scanner: &Scanner,
        mut formatter: Option<&mut Formatter>,
        allowed: &[Rule],
        mode: Mode,
    ) -> io::Result<Vec<String>> {
        if protected::is_lockfile(path, syntax) || authored::has_generated_name(path) {
            return Ok(Vec::new());
        }
        self.source.clear();
        File::open(path)?.read_to_end(&mut self.source)?;
        if u32::try_from(self.source.len()).is_err() {
            return Err(io::Error::other(
                "file is over 4 GiB. Exclude it with .gitignore or .ignore.",
            ));
        }
        let probe = &self.source[..self.source.len().min(BINARY_PROBE)];
        if memchr(0, probe).is_some() || authored::is_generated(probe) {
            return Ok(Vec::new());
        }
        if protected::is_encrypted(&self.source, syntax) {
            return Ok(Vec::new());
        }
        self.scan(scanner);
        let job = Job {
            path,
            syntax,
            scanner,
            allowed,
        };
        let mut lines = Vec::new();
        match self.format(syntax, formatter.as_deref_mut()) {
            Err(problem) => {
                if !problem.is_template() {
                    let (line, column) = Positions::new(&self.source).locate(problem.offset);
                    lines.push(format!(
                        "{}:{line}:{column} format: Left unformatted because {problem}.",
                        path.display()
                    ));
                }
                self.lint(&job);
            }
            Ok(is_changed) if mode == Mode::Check => {
                if is_changed {
                    lines.push(format!(
                        "{}:1:1 format: Not formatted. Run `xfmt` and commit the result.",
                        path.display()
                    ));
                }
                self.lint(&job);
            }
            Ok(is_changed) => {
                if is_changed {
                    std::mem::swap(&mut self.source, &mut self.formatted);
                    self.scan(scanner);
                }
                self.lint(&job);
                let is_fixed = has_fix(&self.findings) && self.fix(&job, formatter, is_changed);
                if is_changed || is_fixed {
                    replace(path, &self.source)?;
                }
            }
        }
        if self.findings.is_empty() {
            return Ok(lines);
        }
        let path = path.display().to_string();
        let mut positions = Positions::new(&self.source);
        lines.extend(self.findings.iter().map(|finding| {
            let (line, column) = positions.locate(finding.offset);
            let name = finding.rule.name();
            format!("{path}:{line}:{column} {name}: {}", finding.message)
        }));
        Ok(lines)
    }

    fn lint(&mut self, job: &Job) {
        self.linter.lint(
            job.path,
            job.syntax,
            &self.source,
            &self.spans,
            &mut self.findings,
        );
        self.findings
            .retain(|finding| !job.allowed.contains(&finding.rule));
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
            if self.format(job.syntax, formatter.as_deref_mut()).is_err() {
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
        syntax: &Syntax,
        formatter: Option<&mut Formatter>,
    ) -> Result<bool, Unformattable> {
        if let Some(formatter) = formatter {
            formatter.format(&self.source, &self.spans, &mut self.formatted)?;
            return Ok(self.formatted != self.source);
        }
        let cleaned = syntax
            .trims_whitespace
            .then(|| whitespace::clean(&self.source, &self.spans))
            .flatten();
        let has_changed = cleaned.is_some();
        self.formatted = cleaned.unwrap_or_default();
        Ok(has_changed)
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
