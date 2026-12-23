use xfmt_layout::{display_width, write_spaces};

use super::{MAX_DEPTH, reader::Reader};
use crate::{
    Unformattable, Widths,
    rows::{Row, Rows},
};

/// Whether a value could be written on one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flat {
    Fits,
    TooWide,
    /// The source breaks an array over several lines, or has a comment in it.
    Broken,
}

pub(super) struct Writer<'a, 'b> {
    pub(super) reader: Reader<'a>,
    pub(super) out: &'b mut Vec<u8>,
    pub(super) rows: &'b mut Rows,
    /// Where the current line of output starts.
    pub(super) line: usize,
    pub(super) widths: Widths,
    pub(super) follows_oracle: bool,
}

impl<'a> Writer<'a, '_> {
    pub(super) fn newline(&mut self) {
        self.out.push(b'\n');
        self.line = self.out.len();
    }

    pub(super) fn comment(&mut self) {
        let text = self.reader.comment();
        self.out.extend_from_slice(text);
    }

    pub(super) fn key(&mut self) -> Result<(), Unformattable> {
        loop {
            let part = self.reader.key_part()?;
            self.out.extend_from_slice(part);
            self.reader.skip_spaces();
            if !self.reader.eat(b'.') {
                return Ok(());
            }
            self.out.push(b'.');
            self.reader.skip_spaces();
        }
    }

    pub(super) fn value(&mut self, indent: usize, depth: usize) -> Result<(), Unformattable> {
        let (at, len, line) = (self.reader.at, self.out.len(), self.line);
        let flat = self.flat(depth)?;
        let opener = self.reader.source[at];
        if flat == Flat::Fits || !matches!(opener, b'[' | b'{') {
            return Ok(());
        }
        self.reader.at = at;
        self.out.truncate(len);
        self.line = line;
        if opener == b'[' {
            self.broken_array(indent, depth)
        } else {
            self.broken_table(indent, depth, flat)
        }
    }

    fn fits(&self, extra: usize) -> bool {
        let line = &self.out[self.line..];
        let limit = self.widths.line;
        line.len() + extra <= limit || display_width(line) + extra <= limit
    }

    fn scalar(&mut self) -> Result<(), Unformattable> {
        let text = self.reader.scalar()?;
        self.out.extend_from_slice(text);
        if let Some(newline) = memchr::memrchr(b'\n', text) {
            self.line = self.out.len() - text.len() + newline + 1;
        }
        Ok(())
    }

    /// Writes a value on one line. The output is only complete if the result is `Fits`.
    fn flat(&mut self, depth: usize) -> Result<Flat, Unformattable> {
        if depth > MAX_DEPTH {
            return self.reader.fail("values are nested more than 128 deep");
        }
        match self.reader.peek() {
            Some(b'[') => self.flat_array(depth),
            Some(b'{') => self.flat_table(depth),
            _ => {
                self.scalar()?;
                Ok(self.width_so_far())
            }
        }
    }

    fn width_so_far(&self) -> Flat {
        if self.fits(0) {
            Flat::Fits
        } else {
            Flat::TooWide
        }
    }

    fn flat_array(&mut self, depth: usize) -> Result<Flat, Unformattable> {
        self.reader.at += 1;
        self.out.push(b'[');
        let mut is_first = true;
        loop {
            let has_newline = self.reader.skip_gap().newlines > 0;
            if self.reader.peek() == Some(b'#') {
                return Ok(Flat::Broken);
            }
            if self.reader.eat(b']') {
                if has_newline && (!is_first || self.follows_oracle) {
                    return Ok(Flat::Broken);
                }
                self.out.push(b']');
                return Ok(self.width_so_far());
            }
            if has_newline {
                return Ok(Flat::Broken);
            }
            if !is_first {
                self.out.extend_from_slice(b", ");
            }
            is_first = false;
            let item = self.flat(depth + 1)?;
            if item != Flat::Fits {
                return Ok(item);
            }
            let has_newline = self.reader.skip_gap().newlines > 0;
            if has_newline || self.reader.peek() == Some(b'#') {
                return Ok(Flat::Broken);
            }
            if !self.reader.eat(b',') && self.reader.peek() != Some(b']') {
                return self
                    .reader
                    .fail("an array item is not followed by a comma or `]`");
            }
        }
    }

    fn flat_table(&mut self, depth: usize) -> Result<Flat, Unformattable> {
        self.table(|writer| writer.flat(depth + 1))
    }

    /// Writes a table that does not fit on its line by breaking the arrays in it.
    fn broken_table(
        &mut self,
        indent: usize,
        depth: usize,
        flat: Flat,
    ) -> Result<(), Unformattable> {
        self.table(|writer| {
            let is_array = writer.reader.peek() == Some(b'[');
            if is_array && flat == Flat::TooWide && writer.is_worth_breaking() {
                writer.broken_array(indent, depth + 1)?;
            } else {
                writer.value(indent, depth + 1)?;
            }
            Ok(Flat::Fits)
        })?;
        Ok(())
    }

    fn is_worth_breaking(&self) -> bool {
        let mut reader = self.reader;
        reader.at += 1;
        reader.skip_gap();
        reader.peek() != Some(b']')
    }

    fn table(
        &mut self,
        mut value: impl FnMut(&mut Self) -> Result<Flat, Unformattable>,
    ) -> Result<Flat, Unformattable> {
        self.reader.at += 1;
        self.reader.skip_spaces();
        if self.reader.eat(b'}') {
            self.out.extend_from_slice(b"{}");
            return Ok(self.width_so_far());
        }
        self.out.extend_from_slice(b"{ ");
        loop {
            self.key()?;
            if !self.reader.eat(b'=') {
                return self.reader.fail("a key is not followed by `=`");
            }
            self.reader.skip_spaces();
            self.out.extend_from_slice(b" = ");
            let written = value(self)?;
            if written != Flat::Fits {
                return Ok(written);
            }
            self.reader.skip_spaces();
            if self.reader.eat(b'}') {
                self.out.extend_from_slice(b" }");
                return Ok(self.width_so_far());
            }
            if !self.reader.eat(b',') {
                return self
                    .reader
                    .fail("an inline table is broken over lines or is not valid TOML");
            }
            self.reader.skip_spaces();
            self.out.extend_from_slice(b", ");
        }
    }

    fn broken_array(&mut self, indent: usize, depth: usize) -> Result<(), Unformattable> {
        if depth > MAX_DEPTH {
            return self.reader.fail("values are nested more than 128 deep");
        }
        self.reader.at += 1;
        self.out.push(b'[');
        let base = self.rows.len();
        let inner = indent + self.widths.indent;
        let mut gap = self.reader.skip_gap();
        if gap.newlines == 0 && self.reader.peek() == Some(b'#') {
            self.out.push(b' ');
            self.comment();
            gap = self.reader.skip_gap();
        }
        let mut is_first = true;
        loop {
            let is_last = self.reader.peek() == Some(b']');
            let blank_lines = if (is_first || is_last) && !self.follows_oracle {
                0
            } else {
                gap.blank_lines().min(2)
            };
            if blank_lines > 0 || self.reader.peek() == Some(b'#') || is_last {
                self.rows.finish(base, self.follows_oracle, self.out);
            }
            for _ in 0..=blank_lines {
                self.newline();
            }
            if is_last {
                self.reader.at += 1;
                write_spaces(self.out, indent);
                self.out.push(b']');
                return Ok(());
            }
            is_first = false;
            write_spaces(self.out, inner);
            if self.reader.peek() == Some(b'#') {
                self.comment();
            } else {
                self.item(base, inner, depth)?;
            }
            gap = self.reader.skip_gap();
        }
    }

    /// Writes one item of a broken array, its comma and the comment after it. Plain values that
    /// share a line in the source keep sharing it.
    fn item(&mut self, base: usize, indent: usize, depth: usize) -> Result<(), Unformattable> {
        let start = self.line;
        let mut comment = None;
        loop {
            let is_plain = self.is_plain();
            self.value(indent, depth + 1)?;
            self.out.push(b',');
            let mut before_comma = self.reader;
            let newlines = before_comma.skip_gap().newlines;
            if before_comma.peek() == Some(b',') {
                self.reader = before_comma;
                self.reader.at += 1;
            } else if before_comma.peek() == Some(b'#') {
                if newlines == 0 {
                    self.reader = before_comma;
                    comment = Some(self.trailing_comment());
                }
                self.skip_late_comma()?;
                break;
            } else if before_comma.peek() != Some(b']') {
                return before_comma.fail("an array item is not followed by a comma or `]`");
            }
            self.reader.skip_spaces();
            if self.reader.peek() == Some(b'#') {
                comment = Some(self.trailing_comment());
                break;
            }
            let ends_row = matches!(self.reader.peek(), None | Some(b'\n' | b']'));
            if self.follows_oracle || !is_plain || ends_row || !self.is_plain() {
                break;
            }
            let mut next = self.reader;
            if !self.fits(next.scalar()?.len() + 2) {
                break;
            }
            self.out.push(b' ');
        }
        let row = Row {
            start,
            comment,
            has_line_break: start != self.line,
        };
        self.rows.push(base, row, self.follows_oracle, self.out);
        Ok(())
    }

    fn is_plain(&self) -> bool {
        !matches!(self.reader.peek(), Some(b'"' | b'\'' | b'[' | b'{'))
    }

    pub(super) fn trailing_comment(&mut self) -> usize {
        self.out.push(b' ');
        let at = self.out.len();
        self.comment();
        at
    }

    /// Handles a comma that comes after the comments that follow an item.
    fn skip_late_comma(&mut self) -> Result<(), Unformattable> {
        let mut ahead = self.reader;
        ahead.skip_gap();
        if ahead.peek() == Some(b',') {
            self.reader = ahead;
            self.reader.at += 1;
            return Ok(());
        }
        while ahead.peek() == Some(b'#') {
            ahead.comment();
            ahead.skip_gap();
        }
        match ahead.peek() {
            Some(b']') => Ok(()),
            Some(b',') => ahead.fail("a comma has more than one comment in front of it"),
            _ => ahead.fail("an array item is not followed by a comma or `]`"),
        }
    }
}
