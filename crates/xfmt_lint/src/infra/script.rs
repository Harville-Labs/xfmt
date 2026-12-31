use std::path::Path;

use memchr::memmem;
use xfmt_syntax::{Kind, Scanner, Span, Syntax};

use crate::{Finding, Rule, comment, shell::Shell};

use super::{
    embedded::language_of_shebang,
    lines::{Line, indent, lines},
};

const CONTINUED: &str =
    "The job stays green when this step fails. Fix what fails, and delete this line.";

/// Adds the comments in the shell scripts of a workflow to those of the YAML around them, and
/// reports the steps that hide a failure.
pub(crate) fn check(
    path: &Path,
    source: &[u8],
    shell: &mut Shell,
    spans: &mut Vec<Span>,
    findings: &mut Vec<Finding>,
) {
    let mut script = Script::default();
    let mut key = None;
    let mut step = Step::default();
    let mut other_shell = false;
    for (start, line) in lines(source) {
        let is_blank = line.trim_ascii().is_empty();
        if let Some(outer) = key {
            if is_blank || indent(line) > outer {
                script.push(start, line);
                continue;
            }
            step.has_check |= script.finish(path, shell, spans, findings);
            key = None;
        }
        if is_blank {
            continue;
        }
        let starts_step = line.trim_ascii_start().starts_with(b"- ");
        if indent(line) < step.indent || (starts_step && indent(line) <= step.indent) {
            step.finish(source, other_shell, findings);
        }
        if starts_step && step.indent == 0 {
            step.first_finding = findings.len();
        }
        if starts_step && step.indent == 0 {
            step.indent = indent(line).max(1);
        }
        let Some(line) = Line::read(start, line) else {
            continue;
        };
        match line.key {
            b"run" if line.value.starts_with(b"|") || line.value.starts_with(b">") => {
                script.is_folded = line.value.starts_with(b">");
                key = Some(line.indent);
            }
            b"run" => {
                let quotes = usize::from(line.plain().len() < line.value.len());
                script.is_line = true;
                script.push(line.value_offset + quotes, line.plain());
                step.has_check |= script.finish(path, shell, spans, findings);
            }
            b"continue-on-error" if line.plain() == b"true" => {
                step.continues = Some(start + line.indent);
            }
            b"shell" => {
                let is_other = !is_shell(line.plain());
                if step.indent == 0 {
                    other_shell = is_other;
                } else {
                    step.other_shell = Some(is_other);
                }
            }
            b"id" => step.name = line.plain().to_vec(),
            _ => {}
        }
    }
    step.has_check |= script.finish(path, shell, spans, findings);
    step.finish(source, other_shell, findings);
    spans.sort_by_key(|span| span.start);
}

/// One item of a `steps:` list.
#[derive(Default)]
struct Step {
    /// The column of its dash, or 0 outside a list.
    indent: usize,
    name: Vec<u8>,
    /// Where it says that the job goes on when it fails.
    continues: Option<usize>,
    has_check: bool,
    /// Whether `shell` names something other than a shell, such as `python` or `pwsh`.
    other_shell: Option<bool>,
    first_finding: usize,
}

impl Step {
    fn finish(&mut self, source: &[u8], other_shell: bool, findings: &mut Vec<Finding>) {
        let step = std::mem::take(self);
        if step.other_shell.unwrap_or(other_shell) {
            findings.truncate(step.first_finding);
            return;
        }
        let result = [&b"steps."[..], &step.name, b".outcome"].concat();
        let is_read = !step.name.is_empty() && memmem::find(source, &result).is_some();
        if let Some(offset) = step.continues.filter(|_| step.has_check && !is_read) {
            findings.push(Finding::new(Rule::IgnoredFailure, offset, CONTINUED));
        }
    }
}

/// Whether the `shell` of a step is one for scripts of `sh` or Bash.
fn is_shell(command: &[u8]) -> bool {
    let program = command.split(|&byte| byte == b' ').next();
    program.is_some_and(|program| matches!(program, b"bash" | b"sh"))
}

/// The text of a script without its indentation.
#[derive(Default)]
pub(super) struct Script {
    text: Vec<u8>,
    indent: Option<usize>,
    /// Where each line starts in the text, and in the file.
    lines: Vec<(usize, usize)>,
    /// It is all on the line of its key, where YAML ends it at a comment.
    is_line: bool,
    /// YAML puts its lines together.
    is_folded: bool,
}

impl Script {
    pub(super) fn push(&mut self, start: usize, line: &[u8]) {
        let is_blank = line.trim_ascii().is_empty();
        let depth = if is_blank {
            indent(line).min(self.indent.unwrap_or(0))
        } else {
            indent(line).min(*self.indent.get_or_insert(indent(line)))
        };
        self.lines.push((self.text.len(), start + depth));
        self.text.extend_from_slice(&line[depth..]);
        if self.is_folded
            && !is_blank
            && let Some(last) = self.text.last_mut().filter(|last| **last == b'\n')
        {
            *last = b' ';
        }
    }

    /// Reads the script, and returns whether it tests, lints, builds or installs something.
    fn finish(
        &mut self,
        path: &Path,
        shell: &mut Shell,
        spans: &mut Vec<Span>,
        findings: &mut Vec<Finding>,
    ) -> bool {
        let mut has_check = false;
        hide_expressions(&mut self.text);
        if !self.text.is_empty() && shell.read(&self.text) {
            if !self.is_line && !self.is_folded {
                spans.extend(shell.comments.iter().filter_map(|span| self.place(*span)));
            }
            has_check = shell.failures(&self.text, false).has_check;
            self.report(path, shell, findings);
        }
        self.clear();
        has_check
    }

    /// Adds a part of a command that is all on one line.
    pub(super) fn append(&mut self, start: usize, text: &[u8]) {
        self.lines.push((self.text.len(), start));
        self.text.extend_from_slice(text);
        self.text.push(b' ');
    }

    /// Lets the next text start a new command.
    pub(super) fn end_command(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with(b"\n") {
            self.text.push(b'\n');
        }
        self.indent = None;
    }

    /// Checks what was read so far as one script.
    pub(super) fn check(&mut self, path: &Path, shell: &mut Shell, findings: &mut Vec<Finding>) {
        hide_expressions(&mut self.text);
        if !self.text.is_empty() && shell.read(&self.text) {
            self.report(path, shell, findings);
        }
        self.clear();
    }

    fn report(&self, path: &Path, shell: &mut Shell, findings: &mut Vec<Finding>) {
        if is_powershell(&self.text) {
            return;
        }
        let mut found = Vec::new();
        shell.check(path, &self.text, &mut found);
        findings.extend(found.into_iter().filter_map(|finding| {
            let offset = self.locate(finding.offset)?;
            Some(Finding { offset, ..finding })
        }));
    }

    /// Adds the comments of a text in any language, or in the one that its first line names.
    pub(super) fn read(
        &mut self,
        language: Option<&'static Syntax>,
        shell: &mut Shell,
        spans: &mut Vec<Span>,
    ) {
        let Some(syntax) = language_of_shebang(&self.text).or(language) else {
            self.clear();
            return;
        };
        let mut found = Vec::new();
        if syntax.name == "Shell" {
            if shell.read(&self.text) {
                found.extend_from_slice(&shell.comments);
            }
        } else {
            Scanner::new(syntax).scan(&self.text, |span| found.push(span));
        }
        let own = comment::after_license(&self.text, &found);
        let comments = own.iter().filter(|span| span.kind != Kind::String);
        spans.extend(comments.filter_map(|span| self.place(*span)));
        self.clear();
    }

    fn clear(&mut self) {
        self.text.clear();
        self.lines.clear();
        self.indent = None;
        self.is_line = false;
        self.is_folded = false;
    }

    fn place(&self, span: Span) -> Option<Span> {
        let start = self.locate(span.start)?;
        Some(Span {
            kind: span.kind,
            start,
            end: start + span.end - span.start,
        })
    }

    /// Where a place in the text is in the file.
    fn locate(&self, offset: usize) -> Option<usize> {
        let line = self.lines.partition_point(|line| line.0 <= offset);
        let &(in_text, in_file) = self.lines[..line].last()?;
        Some(offset - in_text + in_file)
    }
}

/// Whether a script is for the default shell of a Windows runner, which only its text can tell.
fn is_powershell(text: &[u8]) -> bool {
    let is_command = |word: &[u8]| {
        let mut parts = word.split(|&byte| byte == b'-');
        let is_name = |part: Option<&[u8]>| {
            part.is_some_and(|part| {
                part.len() > 1
                    && part[0].is_ascii_uppercase()
                    && part[1].is_ascii_lowercase()
                    && part.iter().all(u8::is_ascii_alphabetic)
            })
        };
        is_name(parts.next()) && is_name(parts.next()) && parts.next().is_none()
    };
    memmem::find_iter(text, b"$").any(|at| {
        text[at + 1..]
            .get(..4)
            .is_some_and(|name| name.eq_ignore_ascii_case(b"env:"))
    }) || lines(text).any(|(_, line)| {
        let first = line.trim_ascii().split(u8::is_ascii_whitespace).next();
        first.is_some_and(is_command)
    })
}

/// Replaces each `${{ expression }}` and `$[[ input ]]`, which aren't shell, with a word that is
/// as long and still tells one from another.
fn hide_expressions(text: &mut [u8]) {
    for (open, close) in [(b"${{", b"}}"), (b"$[[", b"]]")] {
        let mut from = 0;
        while let Some(start) = memmem::find(&text[from..], open).map(|at| from + at) {
            let Some(length) = memmem::find(&text[start..], close) else {
                break;
            };
            from = start + length + close.len();
            for byte in &mut text[start..from] {
                if *byte != b'\n' && !byte.is_ascii_alphanumeric() {
                    *byte = b'_';
                }
            }
        }
    }
}
