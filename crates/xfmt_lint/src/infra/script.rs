use memchr::memmem;
use xfmt_syntax::Span;

use crate::shell::Shell;

use super::lines::{Line, indent, lines};

/// Adds the comments in the shell scripts of a workflow to those of the YAML around them.
pub(crate) fn comments(source: &[u8], shell: &mut Shell, spans: &mut Vec<Span>) {
    let mut script = Script::default();
    let mut key = None;
    for (start, line) in lines(source) {
        if let Some(outer) = key {
            if line.trim_ascii().is_empty() || indent(line) > outer {
                script.push(start, line);
                continue;
            }
            script.finish(shell, spans);
            key = None;
        }
        if let Some(line) = Line::read(start, line)
            && line.key == b"run"
            && line.value.starts_with(b"|")
        {
            key = Some(line.indent);
        }
    }
    script.finish(shell, spans);
    spans.sort_by_key(|span| span.start);
}

/// The text of a script without its indentation.
#[derive(Default)]
struct Script {
    text: Vec<u8>,
    indent: Option<usize>,
    /// Where each line starts in the text, and in the file.
    lines: Vec<(usize, usize)>,
}

impl Script {
    fn push(&mut self, start: usize, line: &[u8]) {
        let is_blank = line.trim_ascii().is_empty();
        let depth = if is_blank {
            indent(line).min(self.indent.unwrap_or(0))
        } else {
            indent(line).min(*self.indent.get_or_insert(indent(line)))
        };
        self.lines.push((self.text.len(), start + depth));
        self.text.extend_from_slice(&line[depth..]);
    }

    fn finish(&mut self, shell: &mut Shell, spans: &mut Vec<Span>) {
        hide_expressions(&mut self.text);
        if shell.read(&self.text) {
            for comment in &shell.comments {
                let line = self.lines.partition_point(|line| line.0 <= comment.start);
                let Some(&(in_text, in_file)) = self.lines[..line].last() else {
                    continue;
                };
                spans.push(Span {
                    kind: comment.kind,
                    start: comment.start - in_text + in_file,
                    end: comment.end - in_text + in_file,
                });
            }
        }
        self.text.clear();
        self.lines.clear();
        self.indent = None;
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
