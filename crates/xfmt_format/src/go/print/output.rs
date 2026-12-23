use super::{Blank, Position, Printer};

/// Stands around text that `align` has to copy as it is.
pub(in crate::go) const VERBATIM: u8 = 0xff;

impl Printer<'_> {
    /// Writes the first `count` blanks that wait.
    pub(super) fn write_blanks(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        let mut at = 0;
        while at < count {
            let blank = self.state.blanks.all()[at];
            match blank {
                Blank::Dropped => {}
                Blank::Indent => self.state.indent += 1,
                Blank::Unindent => self.state.indent = (self.state.indent - 1).max(0),
                Blank::Line | Blank::Section => {
                    let is_label =
                        at + 1 < count && self.state.blanks.all()[at + 1] == Blank::Unindent;
                    if is_label {
                        let blanks = self.state.blanks.all_mut();
                        blanks[at] = Blank::Unindent;
                        blanks[at + 1] = Blank::Section;
                        continue;
                    }
                    self.write_byte(if blank == Blank::Line { b'\n' } else { b'\x0c' }, 1);
                }
                Blank::Space => self.write_byte(b' ', 1),
                Blank::Column => self.write_byte(b'\x0b', 1),
            }
            at += 1;
        }
        self.state.blanks.remove_first(count);
    }

    fn write_indent(&mut self) {
        let indent = self.state.indent as u32;
        if self.state.measured.is_none() {
            let length = self.buffers.output.len() + indent as usize;
            self.buffers.output.resize(length, b'\t');
        } else {
            self.count(indent);
        }
        self.state.position.offset += indent;
        self.state.position.column += indent;
        self.state.column += indent;
    }

    /// Writes a space, the end of a column or a line break `count` times.
    pub(super) fn write_byte(&mut self, byte: u8, count: u32) {
        let mut byte = byte;
        if self.state.ends_alignment {
            match byte {
                b'\t' | b'\x0b' => byte = b' ',
                b'\n' | b'\x0c' => {
                    byte = b'\x0c';
                    self.state.ends_alignment = false;
                }
                _ => {}
            }
        }
        if self.state.column == 1 {
            self.write_indent();
        }
        let is_break = matches!(byte, b'\n' | b'\x0c');
        if self.state.measured.is_none() {
            let length = self.buffers.output.len() + count as usize;
            self.buffers.output.resize(length, byte);
        } else if is_break {
            self.give_up();
        } else {
            self.count(count);
        }
        self.state.position.offset += count;
        if is_break {
            self.state.position.line += count;
            self.state.line += count;
            self.state.position.column = 1;
            self.state.column = 1;
        } else {
            self.state.position.column += count;
            self.state.column += count;
        }
    }

    pub(super) fn write_text(&mut self, position: Position, text: &str, is_literal: bool) {
        if self.state.column == 1 {
            self.write_indent();
        }
        if position.line > 0 {
            self.state.position = position;
        }
        let bytes = text.as_bytes();
        let length = bytes.len() as u32;
        let is_marked = is_literal && bytes.iter().any(|byte| matches!(byte, b'\t'..=b'\x0c'));
        if self.state.measured.is_some() {
            self.count(length);
        } else if is_marked {
            self.buffers.output.push(VERBATIM);
            self.buffers.output.extend_from_slice(bytes);
            self.buffers.output.push(VERBATIM);
        } else {
            self.buffers.output.extend_from_slice(bytes);
        }
        self.state.position.offset += length;
        self.state.position.column += length;
        self.state.column += length;
        if is_marked {
            self.note_breaks(bytes);
        }
        self.state.written = self.state.position;
    }

    /// Moves to the last line of a text that takes several.
    fn note_breaks(&mut self, text: &[u8]) {
        let is_break = |byte: &u8| matches!(byte, b'\n' | b'\x0c');
        let Some(last) = text.iter().rposition(is_break) else {
            return;
        };
        if self.state.measured.is_some() {
            self.give_up();
        }
        let breaks = text.iter().filter(|byte| is_break(byte)).count() as u32;
        self.state.ends_alignment = true;
        self.state.position.line += breaks;
        self.state.line += breaks;
        let column = (text.len() - last) as u32;
        self.state.position.column = column;
        self.state.column = column;
    }
}
