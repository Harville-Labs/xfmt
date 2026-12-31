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
    source: &[u8],
    shell: &mut Shell,
    spans: &mut Vec<Span>,
    findings: &mut Vec<Finding>,
) {
    let mut script = Script::default();
    let mut key = None;
    let mut step = Step::default();
    for (start, line) in lines(source) {
        let is_blank = line.trim_ascii().is_empty();
        if let Some(outer) = key {
            if is_blank || indent(line) > outer {
                script.push(start, line);
                continue;
            }
            step.has_check |= script.finish(shell, spans, findings);
            key = None;
        }
        if is_blank {
            continue;
        }
        let starts_step = line.trim_ascii_start().starts_with(b"- ");
        if indent(line) < step.indent || (starts_step && indent(line) <= step.indent) {
            step.finish(source, findings);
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
                step.has_check |= script.finish(shell, spans, findings);
            }
            b"continue-on-error" if line.plain() == b"true" => {
                step.continues = Some(start + line.indent);
            }
            b"id" => step.name = line.plain().to_vec(),
            _ => {}
        }
    }
    step.has_check |= script.finish(shell, spans, findings);
    step.finish(source, findings);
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
}

impl Step {
    fn finish(&mut self, source: &[u8], findings: &mut Vec<Finding>) {
        let step = std::mem::take(self);
        let result = [&b"steps."[..], &step.name, b".outcome"].concat();
        let is_read = !step.name.is_empty() && memmem::find(source, &result).is_some();
        if let Some(offset) = step.continues.filter(|_| step.has_check && !is_read) {
            findings.push(Finding::new(Rule::IgnoredFailure, offset, CONTINUED));
        }
    }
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
            let failures = shell.failures(&self.text, false);
            has_check = failures.has_check;
            findings.extend(failures.ignored.iter().filter_map(|found| {
                let offset = self.locate(found.offset)?;
                Some(Finding::new(found.rule, offset, found.message))
            }));
        }
        self.clear();
        has_check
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

/// Replaces each `${{ expression }}`, which isn't shell, with a word as long as it is.
fn hide_expressions(text: &mut [u8]) {
    let mut from = 0;
    while let Some(open) = memmem::find(&text[from..], b"${{") {
        let start = from + open;
        let Some(length) = memmem::find(&text[start..], b"}}") else {
            return;
        };
        from = start + length + 2;
        for byte in &mut text[start..from] {
            if *byte != b'\n' {
                *byte = b'x';
            }
        }
    }
}
