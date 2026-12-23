use super::Printer;
use crate::go::{constraint, print::VERBATIM};

fn is_break(byte: u8) -> bool {
    matches!(byte, b'\n' | b'\x0c')
}

fn ends_in_blank(text: &[u8]) -> bool {
    matches!(text, [.., left, right] if is_break(*left) && is_break(*right))
}

/// Adds lines, but no second empty line behind the last.
fn append(out: &mut Vec<u8>, lines: &[u8]) {
    let starts_blank = lines.first().is_some_and(|byte| is_break(*byte));
    let has_blank = starts_blank && (out.is_empty() || ends_in_blank(out));
    out.extend_from_slice(&lines[usize::from(has_blank)..]);
}

fn line_at(output: &[u8], start: usize) -> &[u8] {
    let rest = &output[start..];
    let length = rest.iter().position(|byte| is_break(*byte));
    &rest[..length.map_or(rest.len(), |length| length + 1)]
}

fn comment_at(output: &[u8], start: usize) -> &str {
    let line = line_at(output, start);
    let line = line.strip_prefix(&[VERBATIM]).unwrap_or(line);
    let is_end = |byte: &u8| is_break(*byte) || *byte == VERBATIM;
    let length = line.iter().position(is_end).unwrap_or(line.len());
    std::str::from_utf8(&line[..length]).unwrap_or_default()
}

/// Returns the end of the last empty line before the code or a `/* */` comment.
fn latest_place(output: &[u8]) -> usize {
    let mut place = 0;
    let mut at = 0;
    loop {
        let mut line = line_at(output, at);
        at += line.len();
        while let [b' ' | b'\t', rest @ ..] = line {
            line = rest;
        }
        match line.strip_prefix(&[VERBATIM]).unwrap_or(line) {
            [byte] if is_break(*byte) => place = at,
            [b'/', b'/', .., byte] if is_break(*byte) => {}
            _ => return place,
        }
    }
}

impl Printer<'_> {
    pub(super) fn note_build_line(&mut self, text: &str) {
        let start = self.buffers.output.len();
        if constraint::new_style(text).is_some() {
            self.buffers.build.push(start);
        } else if constraint::old_style(text).is_some() {
            self.buffers.old_build.push(start);
        }
    }

    /// Moves the lines with build conditions to the top, and makes both kinds say the same.
    pub(super) fn fix_build_lines(&mut self) {
        let (new, old) = (&self.buffers.build, &self.buffers.old_build);
        let output = &self.buffers.output;
        let Some(&first) = new.first().or(old.first()) else {
            return;
        };
        let place = latest_place(output).min(first);
        let place = match (new.first(), old.first()) {
            (Some(&new), Some(&old)) if new >= place => place.min(old),
            _ => place,
        };
        let text = |start: &usize| comment_at(output, *start);
        let condition = constraint::combine(new.iter().map(text), old.iter().map(text));
        let old_lines = match &condition {
            Some(condition) if !old.is_empty() => condition.old_lines(),
            _ => Some(Vec::new()),
        };
        let mut result = output[..place].to_vec();
        if let (Some(condition), Some(old_lines)) = (condition, old_lines) {
            result.extend_from_slice(format!("//go:build {condition}\n").as_bytes());
            for line in old_lines {
                result.extend_from_slice(line.as_bytes());
                result.push(b'\n');
            }
        } else {
            for &start in new.iter().chain(old) {
                result.extend_from_slice(line_at(output, start));
            }
        }
        result.push(b'\n');
        let mut removed: Vec<usize> = new.iter().chain(old).copied().collect();
        removed.sort_unstable();
        let mut after = Vec::new();
        let mut start = place;
        for line in removed {
            if line >= start {
                append(&mut after, &output[start..line]);
                start = line + line_at(output, line).len();
            }
        }
        append(&mut after, &output[start..]);
        if ends_in_blank(&after) {
            after.pop();
        }
        result.extend_from_slice(&after);
        self.buffers.output = result;
    }
}
