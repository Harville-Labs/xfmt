use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

use memchr::memchr;
use tempfile::NamedTempFile;
use xfmt_lint::{Finding, lint};
use xfmt_syntax::{Scanner, Span, Syntax};

use crate::whitespace;

const BINARY_PROBE: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Write,
    Check,
}

#[derive(Default)]
pub(crate) struct Worker {
    source: Vec<u8>,
    spans: Vec<Span>,
    findings: Vec<Finding>,
}

impl Worker {
    pub(crate) fn process(
        &mut self,
        path: &Path,
        syntax: &Syntax,
        scanner: &Scanner,
        mode: Mode,
    ) -> io::Result<Vec<String>> {
        self.source.clear();
        File::open(path)?.read_to_end(&mut self.source)?;
        let probe = &self.source[..self.source.len().min(BINARY_PROBE)];
        if memchr(0, probe).is_some() {
            return Ok(Vec::new());
        }
        self.scan(scanner);
        let mut lines = Vec::new();
        if let Some(formatted) = self.format(syntax) {
            match mode {
                Mode::Write => {
                    replace(path, &formatted)?;
                    self.source = formatted;
                    self.scan(scanner);
                }
                Mode::Check => lines.push(format!(
                    "{}:1:1 format: Not formatted. Run `xfmt` and commit the result.",
                    path.display()
                )),
            }
        }
        self.findings.clear();
        lint(syntax, &self.source, &self.spans, &mut self.findings);
        lines.extend(
            self.findings
                .iter()
                .map(|finding| self.render(path, finding)),
        );
        Ok(lines)
    }

    fn scan(&mut self, scanner: &Scanner) {
        self.spans.clear();
        scanner.scan(&self.source, |span| self.spans.push(span));
    }

    fn format(&self, syntax: &Syntax) -> Option<Vec<u8>> {
        if !syntax.trims_whitespace {
            return None;
        }
        whitespace::clean(&self.source, &self.spans)
    }

    fn render(&self, path: &Path, finding: &Finding) -> String {
        let before = &self.source[..finding.offset];
        let line = memchr::memchr_iter(b'\n', before).count() + 1;
        let line_start = memchr::memrchr(b'\n', before).map_or(0, |n| n + 1);
        let column = String::from_utf8_lossy(&before[line_start..])
            .chars()
            .count()
            + 1;
        let name = finding.rule.name();
        format!(
            "{}:{line}:{column} {name}: {}",
            path.display(),
            finding.message
        )
    }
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
