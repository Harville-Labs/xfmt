use xfmt_layout::{display_width, write_spaces};
use xfmt_syntax::Notation;

use super::{
    BYTE_ORDER_MARK, MAX_DEPTH, USUAL_INDENT,
    flat::Flat,
    reader::{Reader, is_number},
    verify,
};
use crate::{Style, Unformattable, Widths};

/// How long a line can be that someone wrote by hand.
const LONGEST_BY_HAND: usize = 100;

/// An object or an array that takes several lines.
#[derive(Debug, Clone, Copy)]
struct Frame {
    closes: u8,
    /// Whether it holds only numbers, which can share a line.
    has_rows: bool,
}

/// What was written last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Last {
    /// The start of the file, or an opening bracket.
    Start,
    Item,
    Comment,
    /// A `/* */` comment that belongs to what follows it on the line.
    Label,
}

pub(crate) struct Document {
    notation: Notation,
    frames: Vec<Frame>,
    flat: Flat,
}

struct Writer<'a, 'b> {
    reader: Reader<'a>,
    out: &'b mut Vec<u8>,
    line_start: usize,
    frames: &'b mut Vec<Frame>,
    flat: &'b mut Flat,
    last: Last,
    /// Where the comma after the last item goes, if there is one in these brackets. A `//`
    /// comment has to come after it.
    comma_place: Option<usize>,
    widths: Widths,
    follows_oracle: bool,
}

/// What lies between two items.
#[derive(Debug, Clone, Copy, Default)]
struct Gap {
    has_comma: bool,
    newlines: usize,
}

impl Document {
    pub(crate) fn new(notation: Notation) -> Self {
        Self {
            notation,
            frames: Vec::new(),
            flat: Flat::default(),
        }
    }

    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let widths = style.widths(USUAL_INDENT);
        let start = if source.starts_with(BYTE_ORDER_MARK) {
            BYTE_ORDER_MARK.len()
        } else {
            0
        };
        if source[start..].trim_ascii().is_empty()
            || is_written_by_a_program(&source[start..], widths)
        {
            out.extend_from_slice(source);
            return Ok(());
        }
        out.reserve(source.len() + source.len() / 8);
        out.extend_from_slice(&source[..start]);
        self.frames.clear();
        self.flat.line_width = widths.line;
        let reader = Reader {
            source,
            at: start,
            notation: self.notation,
        };
        Writer {
            reader,
            line_start: out.len(),
            comma_place: None,
            out,
            frames: &mut self.frames,
            flat: &mut self.flat,
            last: Last::Start,
            widths,
            follows_oracle: !style.hug,
        }
        .write()?;
        verify::same_tokens(
            reader,
            Reader {
                source: out,
                ..reader
            },
        )
    }
}

/// Whether the file is one line that is too long for anyone to have written it by hand.
fn is_written_by_a_program(source: &[u8], widths: Widths) -> bool {
    let line = source.trim_ascii();
    let limit = widths.line.max(LONGEST_BY_HAND);
    line.len() > limit && !line.contains(&b'\n') && display_width(line) > limit
}

impl Writer<'_, '_> {
    fn write(&mut self) -> Result<(), Unformattable> {
        let gap = self.gap()?;
        self.start_item(gap, false);
        self.value()?;
        while let Some(&frame) = self.frames.last() {
            self.item(frame)?;
        }
        if self.gap()?.has_comma || self.reader.peek().is_some() {
            return self.reader.fail("only one value can be in a file");
        }
        self.out.push(b'\n');
        Ok(())
    }

    /// Writes the next item of the innermost brackets, or closes them.
    fn item(&mut self, frame: Frame) -> Result<(), Unformattable> {
        let gap = self.gap()?;
        if self.reader.peek() == Some(frame.closes) {
            self.reader.at += 1;
            self.frames.pop();
            self.new_line(false);
            self.out.push(frame.closes);
            self.end_item();
            return Ok(());
        }
        if let Some(place) = self.comma_place {
            if !gap.has_comma {
                return self.reader.fail("a comma is missing");
            }
            self.out.insert(place, b',');
            self.line_start += usize::from(self.line_start > place);
        }
        self.start_item(gap, frame.has_rows);
        if frame.closes == b'}' {
            self.key()?;
        }
        self.value()
    }

    fn key(&mut self) -> Result<(), Unformattable> {
        let key = self.reader.key()?;
        self.out.extend_from_slice(key);
        self.reader.skip_space();
        if self.reader.peek() == Some(b':') {
            self.reader.at += 1;
            self.reader.skip_space();
            self.out.extend_from_slice(b": ");
        } else if self.reader.peek() != Some(b'/') {
            return self.reader.fail("a colon is missing after a key");
        }
        if self.reader.peek() == Some(b'/') {
            return self
                .reader
                .fail("a comment is between a key and its value. Move it above the key");
        }
        Ok(())
    }

    fn value(&mut self) -> Result<(), Unformattable> {
        let Some(byte @ (b'{' | b'[')) = self.reader.peek() else {
            let scalar = self.reader.scalar()?;
            self.out.extend_from_slice(scalar);
            self.end_item();
            return Ok(());
        };
        let column = display_width(&self.out[self.line_start..]);
        if self.reader.notation != Notation::Manifest
            && self
                .flat
                .write(&mut self.reader, column, self.follows_oracle, self.out)
        {
            self.end_item();
            return Ok(());
        }
        if self.frames.len() == MAX_DEPTH {
            return self.reader.fail("the brackets are nested too deeply");
        }
        self.reader.at += 1;
        self.out.push(byte);
        let closes = if byte == b'{' { b'}' } else { b']' };
        let mut inside = self.reader;
        inside.skip_space();
        if inside.peek() == Some(closes) {
            self.reader.at = inside.at + 1;
            self.out.push(closes);
            self.end_item();
            return Ok(());
        }
        self.frames.push(Frame {
            closes,
            has_rows: byte == b'['
                && self.reader.notation != Notation::Manifest
                && holds_only_numbers(inside),
        });
        self.last = Last::Start;
        self.comma_place = None;
        Ok(())
    }

    fn end_item(&mut self) {
        self.last = Last::Item;
        self.comma_place = Some(self.out.len());
    }

    /// Reads up to the next item or bracket and writes the comments on the way.
    fn gap(&mut self) -> Result<Gap, Unformattable> {
        let mut gap = Gap::default();
        loop {
            gap.newlines += self.reader.skip_space();
            match self.reader.peek() {
                Some(b',') if self.comma_place.is_some() && !gap.has_comma => {
                    self.reader.at += 1;
                    gap.has_comma = true;
                    gap.newlines = 0;
                }
                Some(b'/') => {
                    self.comment(gap)?;
                    gap.newlines = 0;
                }
                _ => return Ok(gap),
            }
        }
    }

    fn comment(&mut self, gap: Gap) -> Result<(), Unformattable> {
        let comment = self.reader.comment()?;
        let mut after = self.reader;
        let ends_line = after.skip_space() > 0 || matches!(after.peek(), None | Some(b'}' | b']'));
        let is_label = comment.starts_with(b"/*") && !ends_line;
        let follows = match self.last {
            Last::Start => false,
            Last::Item => !(is_label && gap.has_comma),
            Last::Comment | Last::Label => true,
        };
        if follows && gap.newlines == 0 {
            self.out.push(b' ');
        } else {
            self.new_line(gap.newlines > 1 && self.last != Last::Start);
        }
        let is_trailing = self.last == Last::Item && follows && gap.newlines == 0;
        self.last = if is_label && !is_trailing {
            Last::Label
        } else {
            Last::Comment
        };
        self.write_comment(comment);
        if is_trailing && !gap.has_comma && comment.starts_with(b"/*") {
            self.comma_place = Some(self.out.len());
        }
        Ok(())
    }

    /// Writes a comment. One with a `*` in front of every line moves as a whole.
    fn write_comment(&mut self, comment: &[u8]) {
        let mut lines = comment.split(|&byte| byte == b'\n');
        self.out.extend_from_slice(lines.next().unwrap_or_default());
        let has_stars = lines
            .clone()
            .all(|line| line.trim_ascii_start().starts_with(b"*"));
        for line in lines {
            self.out.push(b'\n');
            self.line_start = self.out.len();
            if has_stars {
                write_spaces(self.out, self.frames.len() * self.widths.indent + 1);
                self.out.extend_from_slice(line.trim_ascii());
            } else {
                self.out.extend_from_slice(line);
            }
        }
    }

    fn start_item(&mut self, gap: Gap, has_rows: bool) {
        let shares_line = match self.last {
            Last::Label => gap.newlines == 0,
            Last::Item => {
                let can_join = gap.newlines == 0 || (self.follows_oracle && gap.newlines == 1);
                has_rows && can_join && self.has_room()
            }
            Last::Start | Last::Comment => false,
        };
        if shares_line {
            self.out.push(b' ');
        } else {
            self.new_line(gap.newlines > 1 && self.last != Last::Start);
        }
    }

    /// Whether the number at the reader and its comma fit on the line.
    fn has_room(&self) -> bool {
        let mut after = self.reader;
        let word = after.word();
        after.at += word.len();
        let comma = usize::from(after.has_item_after_comma());
        self.out.len() - self.line_start + 1 + word.len() + comma <= self.widths.line
    }

    fn new_line(&mut self, has_blank: bool) {
        if self.frames.is_empty() && self.last == Last::Start {
            return;
        }
        let drops_blank = self.follows_oracle && self.reader.notation == Notation::Manifest;
        if has_blank && !drops_blank {
            self.out.push(b'\n');
        }
        self.out.push(b'\n');
        self.line_start = self.out.len();
        write_spaces(self.out, self.frames.len() * self.widths.indent);
    }
}

/// Whether an array holds several numbers and nothing else but comments.
fn holds_only_numbers(mut reader: Reader) -> bool {
    let mut count = 0;
    loop {
        reader.skip_space();
        match reader.peek() {
            Some(b'/') if reader.comment().is_ok() => {}
            Some(b',') => reader.at += 1,
            Some(b']') => return count > 1,
            _ => {
                let word = reader.word();
                if !is_number(word, reader.notation) {
                    return false;
                }
                reader.at += word.len();
                count += 1;
            }
        }
    }
}
