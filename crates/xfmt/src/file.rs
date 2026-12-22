use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

use memchr::memchr;
use tempfile::NamedTempFile;
use xfmt_lint::{Finding, lint};
use xfmt_syntax::{Scanner, Span, Syntax};

use crate::{position::Positions, whitespace};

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
