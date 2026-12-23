//! Lines up columns with spaces, like Go's `text/tabwriter`, and removes the marks of the printer.

use memchr::memchr2_iter;

use super::print::VERBATIM;

/// The columns that a tab moves on to.
const TAB: usize = 8;
/// How many bytes are searched for a mark at once.
const BLOCK: usize = 16;

/// The text up to a tab or the end of a line.
struct Cell {
    start: usize,
    end: usize,
    width: usize,
    /// The run of cells above and below that it lines up with.
    run: usize,
}

/// Cells in the same column of successive lines.
#[derive(Default)]
struct Run {
    width: usize,
    /// Whether it has a text or a tab, so that it takes up space.
    is_needed: bool,
}

#[derive(Default)]
pub(super) struct Aligner {
    cells: Vec<Cell>,
    /// Where the cells of each line end.
    lines: Vec<usize>,
    runs: Vec<Run>,
    /// The run of each column on the line above.
    open: Vec<usize>,
}

fn is_mark(byte: u8) -> bool {
    matches!(byte, b'\t'..=b'\x0c' | VERBATIM)
}

impl Aligner {
    pub(super) fn align(&mut self, text: &[u8], out: &mut Vec<u8>) {
        out.clear();
        out.reserve(text.len() + text.len() / 8);
        let mut start = 0;
        while start < text.len() {
            let (end, has_columns) = section(&text[start..]);
            let lines = &text[start..start + end];
            if has_columns {
                self.columns(lines, out);
            } else {
                plain(lines, out);
            }
            start += end;
        }
    }

    fn columns(&mut self, text: &[u8], out: &mut Vec<u8>) {
        self.cells.clear();
        self.lines.clear();
        self.runs.clear();
        self.open.clear();
        let mut start = 0;
        let mut at = 0;
        let mut first = 0;
        let mut skipped = 0;
        while at < text.len() {
            let byte = text[at];
            if byte == VERBATIM {
                at += 1 + find(&text[at + 1..], |byte| byte == VERBATIM) + 1;
                skipped += 2;
                continue;
            }
            if !is_mark(byte) {
                at += find_mark(&text[at..]);
                continue;
            }
            let count = text[start..at].iter().filter(|&&byte| byte & 0xc0 != 0x80);
            let width = count.count() - skipped;
            let is_end = matches!(byte, b'\n' | b'\x0c');
            let run = if is_end {
                0
            } else {
                self.join(self.cells.len() - first, width, byte == b'\t')
            };
            self.cells.push(Cell {
                start,
                end: at,
                width,
                run,
            });
            at += 1;
            start = at;
            skipped = 0;
            if is_end {
                self.open.truncate(self.cells.len() - first - 1);
                self.lines.push(self.cells.len());
                first = self.cells.len();
            }
        }
        self.write(text, out);
    }

    /// Adds a cell to the run in its column.
    fn join(&mut self, column: usize, width: usize, is_tab: bool) -> usize {
        if column == self.open.len() {
            self.open.push(self.runs.len());
            self.runs.push(Run::default());
        }
        let index = self.open[column];
        let run = &mut self.runs[index];
        run.width = run.width.max(width + 1);
        run.is_needed |= width > 0 || is_tab;
        index
    }

    fn write(&self, text: &[u8], out: &mut Vec<u8>) {
        let mut first = 0;
        for &end in &self.lines {
            let mut kept = out.len();
            let mut is_indent = true;
            for (index, cell) in self.cells[first..end].iter().enumerate() {
                is_indent &= cell.start == cell.end;
                kept = kept.max(copy(&text[cell.start..cell.end], out));
                let run = &self.runs.get(cell.run);
                let width = run.map_or(0, |run| if run.is_needed { run.width } else { 0 });
                if first + index + 1 == end {
                    break;
                }
                if is_indent {
                    out.resize(out.len() + width.div_ceil(TAB), b'\t');
                } else {
                    out.resize(out.len() + width.saturating_sub(cell.width), b' ');
                }
            }
            first = end;
            trim(kept, out);
            out.push(b'\n');
        }
    }
}

fn find_mark(text: &[u8]) -> usize {
    let (blocks, _) = text.as_chunks::<BLOCK>();
    let has_mark = |block: &[u8; BLOCK]| {
        let marks = block.iter().map(|&byte| is_mark(byte));
        marks.fold(false, |found, is_found| found | is_found)
    };
    let first = blocks.iter().position(has_mark).unwrap_or(blocks.len());
    let start = first * BLOCK;
    start + find(&text[start..], is_mark)
}

fn find(text: &[u8], matches: impl Fn(u8) -> bool) -> usize {
    text.iter()
        .position(|&byte| matches(byte))
        .unwrap_or(text.len())
}

/// Removes the blanks at the end of a line, but not those before `kept`.
fn trim(kept: usize, out: &mut Vec<u8>) {
    while out.len() > kept && matches!(out.last(), Some(b' ' | b'\t')) {
        out.pop();
    }
}

/// Copies text without its marks, and returns where the last marked part ends in `out`.
fn copy(text: &[u8], out: &mut Vec<u8>) -> usize {
    let mut kept = 0;
    for (index, part) in text.split(|&byte| byte == VERBATIM).enumerate() {
        out.extend_from_slice(part);
        if index % 2 == 1 {
            kept = out.len();
        }
    }
    kept
}

/// Returns the length of the lines whose columns depend on each other, and whether they have any
/// besides their indentation.
fn section(text: &[u8]) -> (usize, bool) {
    let mut has_columns = false;
    let mut at = 0;
    while at < text.len() {
        let indent = find(&text[at..], |byte| byte != b'\t');
        at += indent;
        let mut is_alone = indent == 0;
        loop {
            at += find_mark(&text[at..]);
            match text.get(at) {
                None => return (at, has_columns),
                Some(b'\x0c') => return (at + 1, has_columns),
                Some(b'\n') => break,
                Some(&VERBATIM) => {
                    has_columns = true;
                    at += 1 + find(&text[at + 1..], |byte| byte == VERBATIM);
                }
                Some(_) => {
                    has_columns = true;
                    is_alone = false;
                }
            }
            at += 1;
        }
        at += 1;
        if is_alone {
            return (at, has_columns);
        }
    }
    (at, has_columns)
}

fn plain(text: &[u8], out: &mut Vec<u8>) {
    let mut copied = 0;
    for end in memchr2_iter(b'\n', b'\x0c', text) {
        let is_kept = text[end] == b'\n' && !matches!(text[..end].last(), Some(b' ' | b'\t'));
        if !is_kept {
            let start = out.len();
            out.extend_from_slice(&text[copied..end]);
            trim(start, out);
            out.push(b'\n');
            copied = end + 1;
        }
    }
    let start = out.len();
    out.extend_from_slice(&text[copied..]);
    trim(start, out);
}
