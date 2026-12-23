use memchr::memchr;
use xfmt_layout::{display_width, write_spaces};

/// A line of output that can end in a comment.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Row {
    pub(crate) start: usize,
    pub(crate) comment: Option<usize>,
    pub(crate) has_line_break: bool,
}

/// Lines up the comments that end neighbouring lines.
#[derive(Default)]
pub(crate) struct Rows {
    list: Vec<Row>,
    padded: Vec<u8>,
    line_width: usize,
}

impl Rows {
    pub(crate) fn start(&mut self, line_width: usize) {
        self.line_width = line_width;
        self.clear();
    }

    pub(crate) fn clear(&mut self) {
        self.list.clear();
    }

    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }

    /// Adds a line. Without `follows_oracle`, only lines that end in a comment stay together.
    pub(crate) fn push(&mut self, base: usize, row: Row, follows_oracle: bool, out: &mut Vec<u8>) {
        if !follows_oracle && (row.comment.is_none() || row.has_line_break) {
            self.finish(base, follows_oracle, out);
            return;
        }
        self.list.push(row);
    }

    /// Pads the lines added since `base` and forgets them.
    pub(crate) fn finish(&mut self, base: usize, follows_oracle: bool, out: &mut Vec<u8>) {
        let rows = &self.list[base..];
        let can_align = follows_oracle || rows.len() > 1;
        if can_align
            && rows.iter().any(|row| row.comment.is_some())
            && rows.iter().all(|row| !row.has_line_break)
        {
            let line_width = if follows_oracle {
                usize::MAX
            } else {
                self.line_width
            };
            pad(rows, &mut self.padded, line_width, out);
        }
        self.list.truncate(base);
    }
}

fn line_end(at: usize, out: &[u8]) -> usize {
    memchr(b'\n', &out[at..]).map_or(out.len(), |end| at + end)
}

/// Pads the lines, unless that would push a comment past the end of the page.
fn pad(rows: &[Row], padded: &mut Vec<u8>, line_width: usize, out: &mut Vec<u8>) {
    let gap = rows
        .iter()
        .find_map(|row| row.comment)
        .map_or(0, |comment| comment - out[..comment].trim_ascii_end().len());
    let width = |row: &Row| match row.comment {
        Some(comment) => display_width(&out[row.start..comment]).saturating_sub(gap),
        None => display_width(&out[row.start..line_end(row.start, out)]),
    };
    let widest = rows.iter().map(width).max().unwrap_or(0);
    let is_aligned = |row: &Row| row.comment.is_none() || width(row) == widest;
    let comment_width = |at: usize| display_width(&out[at..line_end(at, out)]);
    let longest = rows
        .iter()
        .filter_map(|row| row.comment)
        .map(comment_width)
        .max();
    let is_too_wide = widest + gap + longest.unwrap_or(0) > line_width;
    if is_too_wide || rows.iter().all(is_aligned) {
        return;
    }
    padded.clear();
    let start = rows[0].start;
    let mut copied = start;
    for row in rows {
        let Some(comment) = row.comment else { continue };
        padded.extend_from_slice(&out[copied..comment]);
        write_spaces(padded, widest - width(row));
        copied = comment;
    }
    padded.extend_from_slice(&out[copied..]);
    out.truncate(start);
    out.extend_from_slice(padded);
}
