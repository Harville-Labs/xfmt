use xfmt_layout::{display_width, write_spaces};

use super::{USUAL_INDENT, reader::Reader, settled, value::Writer, verify};
use crate::{
    Style, Unformattable,
    rows::{Row, Rows},
};

const BYTE_ORDER_MARK: &[u8] = "\u{feff}".as_bytes();
const MAX_BLANK_LINES: usize = 2;

/// Neighbouring entries whose `=` may be lined up on purpose.
#[derive(Debug, Clone, Copy)]
struct Block {
    source_start: usize,
    out_start: usize,
    entries: usize,
    /// How far into its line each `=` is, or `None` once two of them differ.
    equals: Option<usize>,
    has_padding: bool,
    widest_key: usize,
}

/// A block that is being written again with its `=` lined up.
#[derive(Debug, Clone, Copy)]
struct Alignment {
    key_width: usize,
    entries_left: usize,
}

/// How much of the source and the output is known to mean the same.
#[derive(Debug, Clone, Copy)]
struct Checked {
    source: usize,
    out: usize,
}

#[derive(Default)]
pub(crate) struct Document {
    rows: Rows,
}

struct Statements<'a, 'b> {
    writer: Writer<'a, 'b>,
    block: Option<Block>,
    alignment: Option<Alignment>,
    checked: Checked,
}

impl Document {
    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let widths = style.widths(USUAL_INDENT);
        self.rows.start(widths.line);
        let start = if source.starts_with(BYTE_ORDER_MARK) {
            out.extend_from_slice(BYTE_ORDER_MARK);
            BYTE_ORDER_MARK.len()
        } else {
            0
        };
        let mut statements = Statements {
            writer: Writer {
                reader: Reader { source, at: start },
                line: out.len(),
                out,
                rows: &mut self.rows,
                widths,
                follows_oracle: !style.hug,
            },
            block: None,
            alignment: None,
            checked: Checked {
                source: start,
                out: start,
            },
        };
        statements.write()
    }
}

impl Statements<'_, '_> {
    fn write(&mut self) -> Result<(), Unformattable> {
        let start = self.writer.out.len();
        loop {
            let line_start = self.writer.reader.at;
            let gap = self.writer.reader.skip_gap();
            let next = self.writer.reader.peek();
            let is_first = self.writer.out.len() == start;
            let blank_lines = if is_first && !self.writer.follows_oracle {
                0
            } else if is_first {
                gap.newlines
            } else {
                gap.blank_lines()
            };
            let is_entry = !matches!(next, None | Some(b'#' | b'['));
            if (!is_entry || blank_lines > 0) && self.end_block() {
                continue;
            }
            if !is_entry || blank_lines > 0 {
                self.end_rows();
            }
            if next.is_none() {
                if !is_first {
                    self.writer.newline();
                }
                return self.check(self.writer.reader.at);
            }
            if !is_first {
                self.writer.newline();
            }
            for _ in 0..blank_lines.min(MAX_BLANK_LINES) {
                self.writer.newline();
            }
            if self.copy_settled(line_start)? {
                continue;
            }
            match next {
                Some(b'#') => self.writer.comment(),
                Some(b'[') => self.header()?,
                _ => self.entry(line_start)?,
            }
            let rest = self.writer.reader;
            if !matches!(rest.peek(), None | Some(b'\n')) {
                return rest.fail("something follows a finished line, or a value is not TOML");
            }
        }
    }

    /// Copies a statement that is already formatted. Returns whether there was one.
    fn copy_settled(&mut self, line_start: usize) -> Result<bool, Unformattable> {
        let writer = &self.writer;
        let (source, start) = (writer.reader.source, writer.reader.at);
        if writer.follows_oracle || self.alignment.is_some() {
            return Ok(false);
        }
        let is_entry = !matches!(source[start], b'[' | b'#');
        let settled = match source[start] {
            b'#' => settled::comment(source, start),
            b'[' => settled::header(source, start, writer.widths),
            _ => settled::entry(source, start, writer.widths),
        };
        let Some(settled) = settled else {
            return Ok(false);
        };
        self.check(start)?;
        if is_entry {
            self.end_rows();
            self.join_block(line_start, settled.key_width, settled.key_width + 1, false);
        }
        let writer = &mut self.writer;
        writer.out.extend_from_slice(&source[start..settled.end]);
        writer.reader.at = settled.end;
        self.checked = Checked {
            source: settled.end,
            out: self.writer.out.len(),
        };
        Ok(true)
    }

    /// Checks the output written since the last check against the source it came from.
    fn check(&mut self, source_end: usize) -> Result<(), Unformattable> {
        let writer = &self.writer;
        let source = &writer.reader.source[self.checked.source..source_end];
        let written = &writer.out[self.checked.out..];
        if [source, written]
            .iter()
            .all(|text| matches!(text, [] | [b'\n'] | [b'\n', b'\n']))
        {
            return Ok(());
        }
        verify::same_tokens(source, written).map_err(|mut problem| {
            problem.offset += self.checked.source;
            problem
        })
    }

    fn join_block(
        &mut self,
        line_start: usize,
        key_width: usize,
        equals: usize,
        has_padding: bool,
    ) {
        match &mut self.block {
            Some(block) => {
                block.entries += 1;
                block.equals = block.equals.filter(|&other| other == equals);
                block.has_padding |= has_padding;
                block.widest_key = block.widest_key.max(key_width);
            }
            None => {
                self.block = Some(Block {
                    source_start: line_start,
                    out_start: self.writer.line,
                    entries: 1,
                    equals: Some(equals),
                    has_padding,
                    widest_key: key_width,
                });
            }
        }
    }

    fn end_rows(&mut self) {
        let follows_oracle = self.writer.follows_oracle;
        self.writer.rows.finish(0, follows_oracle, self.writer.out);
    }

    fn header(&mut self) -> Result<(), Unformattable> {
        let writer = &mut self.writer;
        writer.reader.at += 1;
        writer.out.push(b'[');
        let is_array = writer.reader.eat(b'[');
        if is_array {
            writer.out.push(b'[');
        }
        writer.reader.skip_spaces();
        writer.key()?;
        for _ in 0..=usize::from(is_array) {
            if !writer.reader.eat(b']') {
                return writer.reader.fail("a table name is not closed by `]`");
            }
            writer.out.push(b']');
        }
        writer.reader.skip_spaces();
        if writer.reader.peek() == Some(b'#') {
            writer.trailing_comment();
        }
        Ok(())
    }

    fn entry(&mut self, line_start: usize) -> Result<(), Unformattable> {
        let writer = &mut self.writer;
        let start = writer.line;
        let source_start = writer.reader.at;
        writer.key()?;
        let equals = writer.reader.at;
        if !writer.reader.eat(b'=') {
            return writer.reader.fail("a key is not followed by `=`");
        }
        writer.reader.skip_spaces();
        let key_width = display_width(&writer.out[start..]);
        if let Some(alignment) = &mut self.alignment {
            write_spaces(writer.out, alignment.key_width - key_width);
            alignment.entries_left -= 1;
        } else if !writer.follows_oracle {
            let source = &writer.reader.source[source_start..equals];
            let column = display_width(source);
            let has_padding = source.ends_with(b"  ");
            self.join_block(line_start, key_width, column, has_padding);
        }
        let writer = &mut self.writer;
        writer.out.extend_from_slice(b" = ");
        writer.value(0, 0)?;
        writer.reader.skip_spaces();
        let comment = (writer.reader.peek() == Some(b'#')).then(|| writer.trailing_comment());
        let row = Row {
            start,
            comment,
            has_line_break: start != writer.line,
        };
        let follows_oracle = writer.follows_oracle;
        writer.rows.push(0, row, follows_oracle, writer.out);
        if self
            .alignment
            .is_some_and(|alignment| alignment.entries_left == 0)
        {
            self.alignment = None;
        }
        Ok(())
    }

    /// Ends a run of entries. Returns whether they have to be written again with aligned `=`.
    fn end_block(&mut self) -> bool {
        let Some(block) = self.block.take() else {
            return false;
        };
        if block.entries < 2 || !block.has_padding || block.equals.is_none() {
            return false;
        }
        let writer = &mut self.writer;
        writer.rows.clear();
        writer.reader.at = block.source_start;
        let before = writer.out[..block.out_start].trim_ascii_end().len();
        writer.out.truncate(before);
        writer.line = before;
        if self.checked.out > before {
            self.checked = Checked {
                source: block.source_start,
                out: before,
            };
        }
        self.alignment = Some(Alignment {
            key_width: block.widest_key,
            entries_left: block.entries,
        });
        true
    }
}
