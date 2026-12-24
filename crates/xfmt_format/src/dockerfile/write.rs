use xfmt_layout::write_spaces;

use super::{
    form::Form,
    read::{File, Instruction, Part, directive},
};

const MAX_BLANK_LINES: usize = 2;

pub(super) struct Writer<'a, 'b> {
    pub(super) source: &'a [u8],
    pub(super) out: &'b mut Vec<u8>,
    pub(super) escape: u8,
    pub(super) indent: usize,
}

/// A line of an instruction to write. The numbers are places in the text of the whole instruction.
#[derive(Debug, Clone, Copy)]
struct Line {
    start: usize,
    end: usize,
    /// The spaces before it, or `None` to keep those that it has.
    indent: Option<usize>,
    /// Whether the spaces before the `\` can be a single one.
    has_free_end: bool,
}

impl Writer<'_, '_> {
    pub(super) fn write(&mut self, file: &File, forms: &[Form]) {
        let start = self.out.len();
        let mut forms = forms.iter();
        let mut blank_lines = 0;
        let mut can_hold_settings = true;
        for part in &file.parts {
            if *part == Part::Blank {
                blank_lines += 1;
                continue;
            }
            let is_first = self.out.len() == start;
            let is_setting = match part {
                Part::Comment(comment) => directive(comment.of(self.source)).is_some(),
                _ => false,
            };
            if !is_first || (is_setting && can_hold_settings) {
                let count = blank_lines.min(MAX_BLANK_LINES);
                self.out.resize(self.out.len() + count, b'\n');
            }
            match part {
                Part::Blank => {}
                Part::Comment(comment) => {
                    let line = memchr::memrchr(b'\n', &self.source[..comment.start]);
                    let is_indented = comment.start > line.map_or(0, |newline| newline + 1);
                    if is_setting && is_indented && can_hold_settings {
                        self.out.push(b' ');
                    }
                    self.out.extend_from_slice(comment.of(self.source));
                    self.out.push(b'\n');
                }
                Part::Instruction(instruction) => {
                    if let Some(form) = forms.next() {
                        self.instruction(instruction, form);
                    }
                }
            }
            can_hold_settings &= is_setting && blank_lines == 0;
            blank_lines = 0;
        }
    }

    fn instruction(&mut self, instruction: &Instruction, form: &Form) {
        self.out.extend_from_slice(instruction.keyword);
        let lines = self.lines(instruction, form);
        let mut next = 0;
        let mut comments = Vec::new();
        for row in &instruction.rows {
            if row.is_comment {
                comments.push(row.text);
                continue;
            }
            let Some(line) = lines.get(next) else { break };
            if next > 0 {
                self.end_line(form, &lines[next - 1]);
                for comment in comments.drain(..) {
                    let kept = form.text[line.start..line.end].iter();
                    let kept = kept.take_while(|&&byte| byte == b' ').count();
                    write_spaces(self.out, line.indent.unwrap_or(kept));
                    self.out.extend_from_slice(comment.of(self.source));
                    self.out.push(b'\n');
                }
            }
            self.line(form, line, next == 0);
            next += 1;
        }
        let written = self.out.trim_ascii_end().len();
        self.out.truncate(written);
        self.out.push(b'\n');
        for comment in comments {
            self.out.extend_from_slice(comment.of(self.source));
            self.out.push(b'\n');
        }
        let body = instruction.body.of(self.source);
        if !body.is_empty() || instruction.body.end > instruction.body.start {
            self.out.extend_from_slice(body);
            self.out.push(b'\n');
        }
    }

    fn lines(&self, instruction: &Instruction, form: &Form) -> Vec<Line> {
        let rows = instruction.rows.iter().filter(|row| !row.is_comment);
        let mut lines = Vec::with_capacity(instruction.rows.len());
        let mut start = 0;
        let is_space = |at: usize| {
            form.text
                .get(at)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
        };
        let can_change = |at: usize| {
            let separators = form.separators.as_ref();
            let is_free = separators.is_some_and(|free| free.get(at).copied().unwrap_or(true));
            is_free && (is_space(at) || (at > 0 && is_space(at - 1)))
        };
        for row in rows {
            let end = start + row.text.end - row.text.start;
            lines.push(Line {
                start,
                end,
                indent: (start > 0 && can_change(start)).then_some(0),
                has_free_end: can_change(end),
            });
            start = end;
        }
        let width = |line: &Line| -> usize {
            let text = form.text[line.start..line.end].iter();
            text.map_while(|byte| match byte {
                b' ' => Some(1),
                b'\t' => Some(self.indent),
                _ => None,
            })
            .sum()
        };
        let is_empty = |line: &Line| form.text[line.start..line.end].trim_ascii().is_empty();
        let mut depths: Vec<_> = lines
            .iter()
            .filter(|line| line.indent.is_some() && !is_empty(line))
            .map(width)
            .collect();
        depths.sort_unstable();
        depths.dedup();
        for line in &mut lines {
            let own = width(line);
            if let Some(indent) = &mut line.indent {
                let level = depths.partition_point(|&depth| depth <= own).max(1);
                *indent = level * self.indent;
            }
        }
        lines
    }

    fn line(&mut self, form: &Form, line: &Line, is_first: bool) {
        let mut at = line.start;
        if is_first {
            let text = &form.text[at..line.end];
            at = line.end - text.trim_ascii_start().len();
            if at < line.end {
                self.out.push(b' ');
            }
        } else if let Some(indent) = line.indent {
            let text = &form.text[at..line.end];
            at = line.end - text.trim_ascii_start().len();
            write_spaces(self.out, indent);
        }
        self.text(form, at, line.end);
    }

    /// Ends a line with the byte that continues it.
    fn end_line(&mut self, form: &Form, line: &Line) {
        if line.has_free_end {
            let written = self.out.trim_ascii_end().len();
            let is_empty = form.text[line.start..line.end].trim_ascii().is_empty();
            if !(is_empty && line.start > 0) {
                self.out.truncate(written);
                self.out.push(b' ');
            }
        }
        self.out.push(self.escape);
        self.out.push(b'\n');
    }

    fn text(&mut self, form: &Form, start: usize, end: usize) {
        let is_whole = end == form.text.len();
        let list = form.list.filter(|&list| start <= list && is_whole);
        for at in start..list.unwrap_or(end) {
            let byte = form.text[at];
            let is_space = at < form.plain_until && matches!(byte, b' ' | b'\t');
            let is_keyword = form
                .keywords
                .iter()
                .any(|&(from, to)| (from..to).contains(&at));
            if !is_space {
                let upper = byte.to_ascii_uppercase();
                self.out.push(if is_keyword { upper } else { byte });
            } else if self.out.last() != Some(&b' ') {
                self.out.push(b' ');
            }
        }
        if let Some(list) = list {
            self.list(&form.text[list..end]);
        }
    }

    fn list(&mut self, items: &[u8]) {
        let mut in_string = false;
        let mut is_escaped = false;
        for &byte in items {
            if !in_string && byte.is_ascii_whitespace() {
                continue;
            }
            self.out.push(byte);
            if in_string {
                in_string = is_escaped || byte != b'"';
                is_escaped = byte == b'\\' && !is_escaped;
            } else if byte == b',' {
                self.out.push(b' ');
            } else {
                in_string = byte == b'"';
            }
        }
    }
}
