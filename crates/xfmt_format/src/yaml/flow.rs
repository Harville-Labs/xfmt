use xfmt_layout::{display_width, write_spaces};

use super::{
    MAX_DEPTH,
    reader::{fail, flow, is_blank, line_end, quoted, skip_spaces},
    scalar::write_joined,
};
use crate::{Unformattable, Widths};

/// Whether a collection could be written on one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flat {
    Fits,
    TooWide,
    HasComment,
}

/// Writes one `[` or `{` collection.
pub(super) struct FlowWriter<'a, 'b> {
    /// The source up to the end of the collection.
    pub(super) source: &'a [u8],
    pub(super) at: usize,
    pub(super) out: &'b mut Vec<u8>,
    /// Where the current line of output starts.
    pub(super) line: usize,
    pub(super) widths: Widths,
    pub(super) follows_oracle: bool,
}

#[derive(Debug, Clone, Copy)]
struct Place {
    at: usize,
    out: usize,
    line: usize,
}

impl FlowWriter<'_, '_> {
    /// Writes the collection for the value of a key, or of something else.
    pub(super) fn write(&mut self, indent: usize, is_value: bool) -> Result<(), Unformattable> {
        self.collection(indent, 0, 0, is_value)
    }

    fn peek(&self) -> Option<u8> {
        self.source.get(self.at).copied()
    }

    fn fail<T>(&self, reason: &'static str) -> Result<T, Unformattable> {
        fail(self.at, reason)
    }

    fn eat(&mut self, byte: u8) -> bool {
        let is_next = self.peek() == Some(byte);
        self.at += usize::from(is_next);
        is_next
    }

    fn skip_gap(&mut self) -> usize {
        let mut newlines = 0;
        while let Some(byte @ (b' ' | b'\t' | b'\n')) = self.peek() {
            newlines += usize::from(byte == b'\n');
            self.at += 1;
        }
        newlines
    }

    fn newline(&mut self, indent: usize) {
        self.out.push(b'\n');
        self.line = self.out.len();
        write_spaces(self.out, indent);
    }

    fn place(&self) -> Place {
        Place {
            at: self.at,
            out: self.out.len(),
            line: self.line,
        }
    }

    fn go_back(&mut self, place: Place) {
        self.at = place.at;
        self.out.truncate(place.out);
        self.line = place.line;
    }

    fn width_so_far(&self, reserved: usize) -> Flat {
        let line = &self.out[self.line..];
        let limit = self.widths.line;
        if line.len() + reserved <= limit || display_width(line) + reserved <= limit {
            Flat::Fits
        } else {
            Flat::TooWide
        }
    }

    /// Writes a collection on one line, or broken over several lines if it does not fit.
    fn collection(
        &mut self,
        indent: usize,
        depth: usize,
        reserved: usize,
        is_value: bool,
    ) -> Result<(), Unformattable> {
        let place = self.place();
        let mut flat = self.flat(depth, reserved)?;
        if flat == Flat::Fits {
            return Ok(());
        }
        self.go_back(place);
        if !is_value {
            return self.broken(indent, depth);
        }
        let indent = indent + self.widths.indent;
        if flat == Flat::TooWide {
            self.out.truncate(self.out.trim_ascii_end().len());
            self.newline(indent);
            let place = self.place();
            flat = self.flat(depth, reserved)?;
            if flat == Flat::Fits {
                return Ok(());
            }
            self.go_back(place);
        }
        self.broken(indent, depth)
    }

    /// Writes a collection on one line. The output is only complete if the result is `Fits`.
    fn flat(&mut self, depth: usize, reserved: usize) -> Result<Flat, Unformattable> {
        if depth > MAX_DEPTH {
            return self.fail("brackets are nested more than 128 deep");
        }
        let is_mapping = self.source[self.at] == b'{';
        let close = if is_mapping { b'}' } else { b']' };
        self.out.push(self.source[self.at]);
        self.at += 1;
        self.skip_gap();
        let would_open_template = self.peek() == Some(b'{');
        let is_spaced = is_mapping && (self.follows_oracle || would_open_template);
        let mut is_first = true;
        loop {
            self.skip_gap();
            if self.peek() == Some(b'#') {
                return Ok(Flat::HasComment);
            }
            if self.eat(close) {
                if is_spaced && !is_first {
                    self.out.push(b' ');
                }
                self.out.push(close);
                return Ok(self.width_so_far(reserved));
            }
            if !is_first {
                self.out.extend_from_slice(b", ");
            } else if is_spaced {
                self.out.push(b' ');
            }
            is_first = false;
            let entry = self.entry(None, depth)?;
            if entry != Flat::Fits {
                return Ok(entry);
            }
            self.skip_gap();
            if self.peek() == Some(b'#') {
                return Ok(Flat::HasComment);
            }
            if !self.eat(b',') && self.peek() != Some(close) {
                return self.fail("an item in brackets is not followed by a comma");
            }
        }
    }

    fn node(
        &mut self,
        indent: Option<usize>,
        depth: usize,
        is_value: bool,
    ) -> Result<Flat, Unformattable> {
        match indent {
            Some(indent) => {
                self.collection(indent, depth + 1, 1, is_value && self.follows_oracle)?;
                Ok(Flat::Fits)
            }
            None => self.flat(depth + 1, 0),
        }
    }

    /// Writes an item, or a key and its value. Without an indentation it stays on its line.
    fn entry(&mut self, indent: Option<usize>, depth: usize) -> Result<Flat, Unformattable> {
        let first = self.part(indent, depth, false)?;
        if first != Flat::Fits && indent.is_none() {
            return Ok(first);
        }
        let is_json_key = matches!(self.source[self.at - 1], b'"' | b'\'' | b']' | b'}');
        let mut colon = self.at;
        while is_blank(self.source.get(colon)) && colon < self.source.len() {
            colon += 1;
        }
        let ends_key = |at: usize| {
            let next = self.source.get(at + 1);
            is_json_key || is_blank(next) || matches!(next, Some(b',' | b'[' | b']' | b'{' | b'}'))
        };
        if self.source.get(colon) != Some(&b':') || !ends_key(colon) {
            return Ok(Flat::Fits);
        }
        self.at = colon + 1;
        self.out.push(b':');
        self.skip_gap();
        match self.peek() {
            Some(b'#') => self.fail("a comment is between a key and its value in brackets"),
            Some(b']') => self.fail("a key in `[` brackets has no value"),
            Some(b',' | b'}') => Ok(Flat::Fits),
            _ => {
                self.out.push(b' ');
                self.part(indent, depth, true)
            }
        }
    }

    /// Writes a key or a value.
    fn part(
        &mut self,
        indent: Option<usize>,
        depth: usize,
        is_value: bool,
    ) -> Result<Flat, Unformattable> {
        while matches!(self.peek(), Some(b'&' | b'!')) {
            let rest = &self.source[self.at..];
            let is_end = |&byte: &u8| b" \t\n,[]{}".contains(&byte);
            let length = rest.iter().position(is_end).unwrap_or(rest.len());
            self.out.extend_from_slice(&rest[..length]);
            self.at += length;
            let has_gap = is_blank(self.source.get(self.at));
            self.skip_gap();
            let has_value = has_gap && !matches!(self.peek(), Some(b',' | b']' | b'}'));
            if rest[..length].starts_with(b"!<") || !has_value {
                return self.fail("a tag or an anchor in brackets has no plain value after it");
            }
            self.out.push(b' ');
        }
        match self.peek() {
            Some(b'[' | b'{') => self.node(indent, depth, is_value),
            Some(b'"' | b'\'') => {
                let end = quoted(self.source, self.at)?;
                let text = &self.source[self.at..end];
                let has_blank_line = text
                    .split(|&byte| byte == b'\n')
                    .skip(1)
                    .any(|line| line.trim_ascii().is_empty());
                if has_blank_line || memchr::memmem::find(text, b"\\\n").is_some() {
                    return self.fail("a string in brackets has a line break in its text");
                }
                write_joined(text, self.out);
                self.at = end;
                Ok(self.width_so_far(0))
            }
            _ => self.plain(),
        }
    }

    fn plain(&mut self) -> Result<Flat, Unformattable> {
        let start = self.at;
        let is_indicator = match self.peek() {
            None | Some(b',' | b']' | b'}' | b'#' | b'%' | b'@' | b'`' | b'|' | b'>') => true,
            Some(b'?' | b':') => true,
            Some(b'-') => is_blank(self.source.get(start + 1)),
            _ => false,
        };
        if is_indicator {
            return self.fail("an item in brackets is missing or needs quotes");
        }
        loop {
            let from = self.at;
            while let Some(byte) = self.peek() {
                let next = self.source.get(self.at + 1);
                let is_end = match byte {
                    b',' | b'[' | b']' | b'{' | b'}' | b'\n' => true,
                    b':' => {
                        is_blank(next) || matches!(next, Some(b',' | b'[' | b']' | b'{' | b'}'))
                    }
                    b'#' => is_blank(self.source.get(self.at - 1)),
                    _ => false,
                };
                if is_end {
                    break;
                }
                self.at += 1;
            }
            let text = self.source[from..self.at].trim_ascii_end();
            if self.source.get(from + text.len()) == Some(&b'\t') {
                return self.fail("a tab follows a value that has no quotes");
            }
            self.out.extend_from_slice(text);
            if self.peek() != Some(b'\n') {
                self.at = from + text.len();
                break;
            }
            let newlines = self.skip_gap();
            if matches!(self.peek(), None | Some(b',' | b']' | b'}' | b'#' | b':')) {
                break;
            }
            if newlines > 1 {
                return self.fail("a value in brackets has a blank line in it");
            }
            self.out.push(b' ');
        }
        Ok(self.width_so_far(0))
    }

    /// Whether the collection holds a single item that is itself in brackets.
    fn is_sole_collection(&self) -> Result<bool, Unformattable> {
        let mut inner = FlowWriter {
            source: self.source,
            at: self.at + 1,
            out: &mut Vec::new(),
            line: 0,
            widths: self.widths,
            follows_oracle: false,
        };
        inner.skip_gap();
        if self.source[self.at] != b'[' || !matches!(inner.peek(), Some(b'[' | b'{')) {
            return Ok(false);
        }
        inner.at = flow(self.source, inner.at)?;
        inner.skip_gap();
        inner.eat(b',');
        inner.skip_gap();
        Ok(inner.peek() == Some(b']'))
    }

    /// Writes `[{` and `}]` on shared lines, unless the item fits on a line of its own.
    fn hugged(&mut self, indent: usize, depth: usize) -> Result<bool, Unformattable> {
        if self.follows_oracle || !self.is_sole_collection()? {
            return Ok(false);
        }
        let place = self.place();
        self.newline(indent + self.widths.indent);
        self.at += 1;
        self.skip_gap();
        let fits = self.flat(depth + 1, 1)? == Flat::Fits;
        self.go_back(place);
        if fits {
            return Ok(false);
        }
        self.out.push(b'[');
        self.at += 1;
        self.skip_gap();
        self.broken(indent, depth + 1)?;
        self.skip_gap();
        self.eat(b',');
        self.skip_gap();
        self.at += 1;
        self.out.push(b']');
        Ok(true)
    }

    /// Writes a collection with each of its items on a line.
    fn broken(&mut self, indent: usize, depth: usize) -> Result<(), Unformattable> {
        if depth > MAX_DEPTH {
            return self.fail("brackets are nested more than 128 deep");
        }
        if self.hugged(indent, depth)? {
            return Ok(());
        }
        let open = self.source[self.at];
        let close = if open == b'{' { b'}' } else { b']' };
        self.out.push(open);
        self.at += 1;
        let inner = indent + self.widths.indent;
        let mut newlines = self.skip_gap();
        if newlines == 0 && self.peek() == Some(b'#') {
            self.trailing_comment();
            newlines = self.skip_gap();
        }
        let mut is_first = true;
        let mut follows_number = false;
        while self.peek() != Some(close) {
            let number = self.number();
            let joins_row = follows_number && newlines == 0 && number > 0;
            follows_number = number > 0;
            if joins_row && self.width_so_far(number + 2) == Flat::Fits {
                self.out.push(b' ');
            } else {
                if newlines > 1 && !is_first {
                    self.newline(0);
                }
                self.newline(inner);
            }
            is_first = false;
            if self.peek() == Some(b'#') {
                self.comment();
            } else {
                self.entry(Some(inner), depth)?;
                self.out.push(b',');
                self.after_entry(close)?;
            }
            newlines = self.skip_gap();
        }
        self.at += 1;
        self.newline(indent);
        self.out.push(close);
        Ok(())
    }

    /// Returns the length of the number that is the next item, or 0. Numbers in a row stay in it.
    fn number(&self) -> usize {
        let rest = &self.source[self.at..];
        let is_part = |byte: &&u8| byte.is_ascii_digit() || b"+-._eE".contains(byte);
        let length = rest.iter().take_while(is_part).count();
        let is_number = !self.follows_oracle
            && rest[..length].iter().any(u8::is_ascii_digit)
            && matches!(rest.get(length), Some(b',' | b']' | b' ' | b'\n'));
        if is_number { length } else { 0 }
    }

    /// Reads the comma after an item, and the comment on its line.
    fn after_entry(&mut self, close: u8) -> Result<(), Unformattable> {
        self.at = skip_spaces(self.source, self.at);
        let has_early_comment = self.peek() == Some(b'#');
        if has_early_comment {
            self.trailing_comment();
        }
        let place = self.place();
        self.skip_gap();
        if self.eat(b',') {
            self.at = skip_spaces(self.source, self.at);
            if self.peek() == Some(b'#') && !has_early_comment {
                self.trailing_comment();
            }
            return Ok(());
        }
        while self.peek() == Some(b'#') {
            self.at = line_end(self.source, self.at);
            self.skip_gap();
        }
        if self.peek() != Some(close) {
            return self.fail("an item in brackets is not followed by a comma");
        }
        self.go_back(place);
        Ok(())
    }

    fn comment(&mut self) {
        let end = line_end(self.source, self.at);
        let text = self.source[self.at..end].trim_ascii_end();
        self.out.extend_from_slice(text);
        self.at = end;
    }

    fn trailing_comment(&mut self) {
        write_spaces(self.out, if self.follows_oracle { 1 } else { 2 });
        self.comment();
    }
}
