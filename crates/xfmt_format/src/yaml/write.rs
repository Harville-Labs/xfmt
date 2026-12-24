use memchr::memchr;
use xfmt_layout::{display_width, write_spaces};

use super::{
    DASH_WIDTH,
    event::{Event, Kind},
    flow::FlowWriter,
    scalar::{write_block, write_scalar},
};
use crate::{
    Unformattable, Widths,
    rows::{Row, Rows},
};

pub(super) struct Writer<'a> {
    pub(super) source: &'a [u8],
    pub(super) out: &'a mut Vec<u8>,
    pub(super) rows: &'a mut Rows,
    /// The column of the collection at each depth that the current line is inside.
    pub(super) columns: &'a mut Vec<usize>,
    pub(super) widths: Widths,
    pub(super) follows_oracle: bool,
}

/// Flux writes one space before its marker each time it updates the image on that line.
const FLUX_MARKER: &[u8] = b"# {\"$";

/// The comments that share a column, from the first of them.
#[derive(Debug, Clone, Copy)]
struct Column {
    in_source: u32,
    in_output: usize,
    /// Where the line of the last one ends in the output.
    end: usize,
}

impl Column {
    /// Whether the comment is below the last one, whose line ends just before this one.
    fn has(self, comment: &Event, line: usize) -> bool {
        self.in_source == comment.column && self.end + 1 == line
    }
}

impl Writer<'_> {
    pub(super) fn write(&mut self, events: &[Event]) -> Result<(), Unformattable> {
        self.rows.start(self.widths.line);
        self.columns.clear();
        self.columns.push(0);
        let start = self.out.len();
        let mut line = start;
        let mut previous = None;
        let mut column: Option<Column> = None;
        for (index, event) in events.iter().enumerate() {
            let text = event.text(self.source);
            let depth = event.depth as usize;
            let indent = self.columns[depth];
            if event.kind == Kind::Trailing && text.starts_with(FLUX_MARKER) {
                self.out.push(b' ');
                self.out.extend_from_slice(text);
                column = None;
                previous = Some(event.kind);
                continue;
            }
            if event.kind == Kind::Trailing {
                write_spaces(self.out, self.comment_gap());
                if !column.is_some_and(|column| column.has(event, line)) {
                    self.rows.finish(0, false, self.out);
                    line = line_start(self.out);
                }
                column = Some(self.lined_up(event, line));
                previous = Some(event.kind);
                continue;
            }
            let next_line = self.out.len() + 1;
            if let Some(above) = column.filter(|column| {
                event.kind == Kind::Comment
                    && !event.has_blank
                    && !self.follows_oracle
                    && column.has(event, next_line)
            }) {
                self.out.push(b'\n');
                write_spaces(self.out, above.in_output);
                line = next_line;
                column = Some(self.lined_up(event, line));
                previous = Some(event.kind);
                continue;
            }
            if !shares_line(event, previous) {
                if self.out.len() > start {
                    self.out.push(b'\n');
                }
                if event.has_blank {
                    self.out.push(b'\n');
                }
                line = self.out.len();
                write_spaces(self.out, indent);
            } else {
                self.out.push(b' ');
            }
            match event.kind {
                Kind::Key => {
                    self.key(text);
                    self.open(depth, indent + self.widths.indent);
                }
                Kind::Dash => {
                    self.out.push(b'-');
                    self.open(depth, indent + DASH_WIDTH);
                }
                Kind::Scalar => {
                    self.scalar(text, indent, line, previous == Some(Kind::Key));
                    line = line_start(self.out).max(line);
                }
                Kind::Block => {
                    let gap = self.comment_gap();
                    let width = self.widths.indent;
                    let indent = self.columns[depth - 1] + width;
                    write_block(text, event.column as usize, (indent, width), gap, self.out)
                        .map_err(|problem| moved(problem, event.start as usize))?;
                }
                Kind::Flow => {
                    let is_value = previous == Some(Kind::Key)
                        || (previous == Some(Kind::Property) && follows_key(&events[..index]));
                    self.flow(event, indent, is_value, line)?;
                    line = line_start(self.out).max(line);
                }
                _ => self.out.extend_from_slice(text),
            }
            previous = Some(event.kind);
        }
        self.rows.finish(0, false, self.out);
        Ok(())
    }

    /// Notes the column of what is inside the collection at `depth`.
    fn open(&mut self, depth: usize, column: usize) {
        self.columns.truncate(depth + 1);
        self.columns.push(column);
    }

    /// Writes a comment that stays in the column of the comments next to it.
    fn lined_up(&mut self, event: &Event, line: usize) -> Column {
        let comment = self.out.len();
        self.out.extend_from_slice(event.text(self.source));
        if !self.follows_oracle {
            let row = Row {
                start: line,
                comment: Some(comment),
                has_line_break: false,
            };
            self.rows.push(0, row, false, self.out);
        }
        Column {
            in_source: event.column,
            in_output: display_width(&self.out[line..comment]),
            end: self.out.len(),
        }
    }

    /// Writes the value of a key. One of several lines starts on its own line if it is too wide.
    fn scalar(&mut self, text: &[u8], indent: usize, line: usize, is_value: bool) {
        let start = self.out.len();
        write_scalar(text, indent, self.out);
        let first_end = memchr(b'\n', &self.out[start..]).map(|end| start + end);
        if is_value
            && first_end.is_some_and(|end| display_width(&self.out[line..end]) > self.widths.line)
        {
            self.out.truncate(start - 1);
            self.out.push(b'\n');
            write_spaces(self.out, indent);
            write_scalar(text, indent, self.out);
        }
    }

    fn comment_gap(&self) -> usize {
        if self.follows_oracle { 1 } else { 2 }
    }

    fn key(&mut self, text: &[u8]) {
        let mut rest = text;
        while matches!(rest.first(), Some(b'&' | b'!')) {
            let end = super::reader::word_end(rest, 0);
            self.out.extend_from_slice(&rest[..end]);
            self.out.push(b' ');
            rest = rest[end..].trim_ascii_start();
        }
        write_scalar(rest, 0, self.out);
        self.out
            .extend_from_slice(if rest[0] == b'*' { b" :" } else { b":" });
    }

    fn flow(
        &mut self,
        event: &Event,
        indent: usize,
        is_value: bool,
        line: usize,
    ) -> Result<(), Unformattable> {
        let is_value = is_value && !self.out[line..].trim_ascii().is_empty();
        let mut writer = FlowWriter {
            source: &self.source[..event.end as usize],
            at: event.start as usize,
            line,
            out: self.out,
            widths: self.widths,
            follows_oracle: self.follows_oracle,
        };
        writer.write(
            indent - if is_value { self.widths.indent } else { 0 },
            is_value,
        )
    }
}

fn moved(mut problem: Unformattable, by: usize) -> Unformattable {
    problem.offset += by;
    problem
}

fn line_start(out: &[u8]) -> usize {
    memchr::memrchr(b'\n', out).map_or(0, |newline| newline + 1)
}

/// Whether something goes on the line of what comes before it.
fn shares_line(event: &Event, previous: Option<Kind>) -> bool {
    match event.kind {
        Kind::Key | Kind::Dash => event.opens && previous == Some(Kind::Dash),
        Kind::Property | Kind::Scalar | Kind::Block | Kind::Flow => {
            matches!(previous, Some(Kind::Key | Kind::Dash | Kind::Property))
        }
        _ => false,
    }
}

/// Whether the anchor and tag that end these events belong to the value of a key.
fn follows_key(events: &[Event]) -> bool {
    let mut before = events.iter().rev();
    let first = before.find(|event| event.kind != Kind::Property);
    first.is_some_and(|event| event.kind == Kind::Key)
}
