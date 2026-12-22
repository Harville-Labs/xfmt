use memchr::memchr;
use xfmt_layout::Doc;
use xfmt_syntax::{Kind as SpanKind, Span};

use super::{
    head::Head,
    token::{Comment, Kind, Token},
};
use crate::Unformattable;

const TAB: u32 = 8;

const OTHER: u8 = 0;
pub(super) const WORD: u8 = 1;
pub(super) const DIGIT: u8 = 2;
pub(super) const BLANK: u8 = 3;
pub(super) const QUOTE: u8 = 4;

pub(super) static CLASS: [u8; 256] = classes();

const fn classes() -> [u8; 256] {
    let mut table = [OTHER; 256];
    let mut byte = 0;
    while byte < 256 {
        table[byte] = match byte as u8 {
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | 0x80..=0xFF => WORD,
            b'0'..=b'9' => DIGIT,
            b' ' | b'\t' | 0x0C | b'\r' => BLANK,
            b'"' | b'\'' => QUOTE,
            _ => OTHER,
        };
        byte += 1;
    }
    table
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    Newline,
    Semicolon,
    Header,
}

/// One simple statement, compound statement header or decorator.
#[derive(Debug)]
pub(crate) struct Unit {
    pub(crate) head: Head,
    pub(crate) end: End,
    pub(crate) tokens: Vec<Token>,
    pub(crate) comments: Vec<Comment>,
    pub(crate) leading: Vec<Comment>,
    pub(crate) powers: Vec<u32>,
    pub(crate) starts_line: bool,
    pub(crate) column: u32,
    pub(crate) newlines: u32,
    pub(crate) has_inner_comment: bool,
}

impl Unit {
    pub(crate) fn new() -> Self {
        Self {
            head: Head::Expression,
            end: End::Newline,
            tokens: Vec::new(),
            comments: Vec::new(),
            leading: Vec::new(),
            powers: Vec::new(),
            starts_line: true,
            column: 0,
            newlines: 0,
            has_inner_comment: false,
        }
    }

    pub(crate) fn kind(&self, at: usize) -> Kind {
        self.tokens.get(at).map_or(Kind::End, |token| token.kind)
    }
}

/// Where a lexer is, to read ahead and come back.
#[derive(Clone, Copy)]
pub(super) struct Position<'a> {
    at: usize,
    spans: &'a [Span],
    starts_line: bool,
}

pub(crate) struct Lexer<'a> {
    pub(crate) source: &'a [u8],
    pub(crate) at: usize,
    pub(super) spans: &'a [Span],
    starts_line: bool,
    is_nested: bool,
    pub(crate) opens: Vec<u32>,
}

impl<'a> Lexer<'a> {
    pub(crate) fn new(source: &'a [u8], spans: &'a [Span], at: usize) -> Self {
        Self {
            source,
            at,
            spans,
            starts_line: true,
            is_nested: false,
            opens: Vec::new(),
        }
    }

    /// Reads one expression whose line breaks mean nothing, as in an f-string field.
    pub(crate) fn nested(source: &'a [u8], spans: &'a [Span]) -> Self {
        Self {
            is_nested: true,
            ..Self::new(source, spans, 0)
        }
    }

    pub(super) fn byte(&self, at: usize) -> u8 {
        self.source.get(at).copied().unwrap_or(0)
    }

    pub(crate) fn fail<T>(&self, at: usize, reason: &'static str) -> Result<T, Unformattable> {
        Err(Unformattable { offset: at, reason })
    }

    /// Reads the next unit. Returns false when only comments were left, which are in `leading`.
    pub(crate) fn next(&mut self, unit: &mut Unit, doc: &mut Doc) -> Result<bool, Unformattable> {
        if !self.approach(unit)? {
            return Ok(false);
        }
        self.finish(unit, doc)?;
        Ok(true)
    }

    /// Reads the comments and indentation before the next unit, and returns whether there is
    /// one.
    pub(crate) fn approach(&mut self, unit: &mut Unit) -> Result<bool, Unformattable> {
        unit.tokens.clear();
        unit.comments.clear();
        unit.leading.clear();
        unit.powers.clear();
        unit.has_inner_comment = false;
        unit.head = Head::Expression;
        unit.starts_line = self.starts_line;
        unit.end = End::Newline;
        unit.newlines = 0;
        self.opens.clear();
        if self.starts_line {
            return self.leading(unit);
        }
        Ok(true)
    }

    /// Reads the tokens of the unit that `approach` found.
    pub(crate) fn finish(&mut self, unit: &mut Unit, doc: &mut Doc) -> Result<(), Unformattable> {
        self.tokens(unit, doc)?;
        if unit.tokens.is_empty() {
            return self.fail(
                self.at.min(self.source.len()),
                "a statement is missing here",
            );
        }
        Ok(())
    }

    pub(super) fn place(&self) -> Position<'a> {
        Position {
            at: self.at,
            spans: self.spans,
            starts_line: self.starts_line,
        }
    }

    pub(super) fn go_back(&mut self, place: Position<'a>) {
        self.at = place.at;
        self.spans = place.spans;
        self.starts_line = place.starts_line;
    }

    pub(super) fn is_at_line_start(&self) -> bool {
        self.starts_line
    }

    /// Returns where a block body ends when it is only `...`, given its header's column.
    pub(crate) fn stub_body(&self, column: u32) -> Option<usize> {
        let blanks = self.source.get(self.at..)?;
        let skipped = blanks.iter().position(|byte| !byte.is_ascii_whitespace())?;
        let start = self.at + skipped;
        let end = start + 3;
        if !self.source[start..].starts_with(b"...") {
            return None;
        }
        let rest = &self.source[end..];
        let line = memchr(b'\n', rest).unwrap_or(rest.len());
        let after = rest[..line].trim_ascii_start();
        if !after.is_empty() && after[0] != b'#' {
            return None;
        }
        let mut width = 0;
        for byte in &rest[line..] {
            match byte {
                b' ' => width += 1,
                b'\t' => width = (width / TAB + 1) * TAB,
                b'\n' | b'\r' | 0x0C => width = 0,
                _ => return (width <= column).then_some(end),
            }
        }
        Some(end)
    }

    /// Continues after a stub body, returning the comment on its line.
    pub(crate) fn resume_after_stub(
        &mut self,
        end: usize,
    ) -> Result<Option<Comment>, Unformattable> {
        self.at = end;
        self.starts_line = true;
        self.skip_blanks();
        let start = self.at;
        let comment = if self.byte(start) == b'#' {
            let end = self.comment_end()?;
            Some(Comment {
                start: start as u32,
                end: end as u32,
                before: 0,
                own_line: false,
                newlines: 0,
                column: 0,
            })
        } else {
            None
        };
        self.at += usize::from(self.at < self.source.len());
        Ok(comment)
    }

    fn leading(&mut self, unit: &mut Unit) -> Result<bool, Unformattable> {
        let mut newlines = 1;
        let mut column = 0;
        loop {
            match self.byte(self.at) {
                b' ' => column += 1,
                b'\t' => column = (column / TAB + 1) * TAB,
                0x0C => column = 0,
                b'\r' => {}
                b'\n' => {
                    newlines += 1;
                    column = 0;
                }
                b'#' => {
                    let start = self.at;
                    let end = self.comment_end()?;
                    unit.leading.push(Comment {
                        start: start as u32,
                        end: end as u32,
                        before: 0,
                        own_line: true,
                        newlines,
                        column,
                    });
                    self.at = end;
                    newlines = 0;
                    continue;
                }
                b'\\' if matches!(self.byte(self.at + 1), b'\n' | b'\r') => {
                    return self.fail(self.at, "a line holds only a backslash");
                }
                _ => break,
            }
            self.at += 1;
        }
        unit.newlines = newlines;
        unit.column = column;
        Ok(self.at < self.source.len())
    }

    fn comment_end(&mut self) -> Result<usize, Unformattable> {
        match self.span_at(self.at) {
            Some(span) if span.kind != SpanKind::String => {
                let text = &self.source[span.start..span.end];
                let kept = text
                    .iter()
                    .rposition(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | 0x0C))
                    .map_or(1, |last| last + 1);
                self.at = span.end;
                Ok(span.start + kept)
            }
            _ => self.fail(self.at, "a comment starts where none was expected"),
        }
    }

    /// Returns where the string whose prefix or quote is at `at` ends, without moving past it.
    pub(crate) fn string_at(&mut self, at: usize) -> Option<usize> {
        while self.spans.first()?.start < at {
            self.spans = &self.spans[1..];
        }
        let span = self.spans[0];
        (span.start <= at + 1 && span.kind == SpanKind::String).then_some(span.end)
    }

    pub(super) fn span_at(&mut self, at: usize) -> Option<Span> {
        while let Some((first, rest)) = self.spans.split_first() {
            if first.start == at {
                self.spans = rest;
                return Some(*first);
            }
            if first.start > at {
                return None;
            }
            self.spans = rest;
        }
        None
    }

    fn tokens(&mut self, unit: &mut Unit, doc: &mut Doc) -> Result<(), Unformattable> {
        let mut lambdas = 0;
        let mut newlines = 0;
        let mut line = 0;
        loop {
            let start = self.at;
            let byte = self.byte(start);
            match CLASS[usize::from(byte)] {
                WORD => {
                    self.word(unit, doc)?;
                    if unit.kind(unit.tokens.len() - 1) == Kind::Lambda && self.opens.is_empty() {
                        lambdas += 1;
                    }
                }
                DIGIT => self.number(unit, doc),
                BLANK => {
                    self.at += 1;
                    continue;
                }
                QUOTE => self.string(unit, doc, start)?,
                _ => match byte {
                    b'\n' => {
                        self.at += 1;
                        if self.opens.is_empty() && !self.is_nested {
                            self.starts_line = true;
                            return Ok(());
                        }
                        newlines += 1;
                        continue;
                    }
                    0 if start >= self.source.len() => return self.end_of_file(unit),
                    b'#' if line > 0 && self.opens.is_empty() && !unit.tokens.is_empty() => {
                        self.at = line;
                        self.starts_line = true;
                        return Ok(());
                    }
                    b'#' => {
                        let end = self.comment_end()?;
                        unit.comments.push(Comment {
                            start: start as u32,
                            end: end as u32,
                            before: unit.tokens.len() as u32,
                            own_line: newlines > 0,
                            newlines,
                            column: 0,
                        });
                        newlines = 0;
                        unit.has_inner_comment |= !self.opens.is_empty();
                        continue;
                    }
                    b'\\' => {
                        let next = if self.byte(start + 1) == b'\r' { 2 } else { 1 };
                        if self.byte(start + next) != b'\n' {
                            return self.fail(start, "a backslash is not at the end of its line");
                        }
                        self.at += next + 1;
                        line = self.at;
                        continue;
                    }
                    b';' if self.opens.is_empty() => {
                        self.at += 1;
                        self.skip_after_semicolon();
                        unit.end = End::Semicolon;
                        return Ok(());
                    }
                    b'.' if self.byte(start + 1).is_ascii_digit() => self.number(unit, doc),
                    _ => self.operator(unit, byte)?,
                },
            }
            let may_end = byte == b':' && self.opens.is_empty() && unit.head.is_compound();
            if may_end && self.ends_header(unit, &mut lambdas) {
                return self.header_end(unit);
            }
            newlines = 0;
            line = 0;
        }
    }

    fn end_of_file(&mut self, unit: &Unit) -> Result<(), Unformattable> {
        if let Some(&open) = self.opens.last() {
            let start = unit.tokens[open as usize].start as usize;
            return self.fail(start, "this bracket is never closed");
        }
        self.starts_line = true;
        Ok(())
    }

    /// Whether the colon just read ends a header, and not a lambda's parameters or the name of
    /// an annotated variable.
    fn ends_header(&self, unit: &mut Unit, lambdas: &mut usize) -> bool {
        if *lambdas > 0 {
            *lambdas -= 1;
            return false;
        }
        if unit.kind(unit.tokens.len() - 1) != Kind::Colon {
            return false;
        }
        if self.is_annotated_name(unit) {
            unit.head = Head::Expression;
            return false;
        }
        true
    }

    /// Whether `match` or `case` before a colon is the name of an annotated variable.
    fn is_annotated_name(&self, unit: &Unit) -> bool {
        match unit.head {
            Head::Case => unit.tokens.len() == 2,
            Head::Match => {
                let rest = self.source[self.at..].iter();
                let next = rest
                    .copied()
                    .find(|&byte| CLASS[usize::from(byte)] != BLANK);
                !matches!(next, None | Some(b'\n' | b'#' | b'\\'))
            }
            _ => false,
        }
    }

    fn header_end(&mut self, unit: &mut Unit) -> Result<(), Unformattable> {
        unit.end = End::Header;
        self.starts_line = false;
        self.skip_blanks();
        if self.byte(self.at) == b'#' {
            let start = self.at;
            let end = self.comment_end()?;
            unit.comments.push(Comment {
                start: start as u32,
                end: end as u32,
                before: unit.tokens.len() as u32,
                own_line: false,
                newlines: 0,
                column: 0,
            });
        }
        if matches!(self.byte(self.at), b'\n' | 0) {
            self.at += 1;
            self.starts_line = true;
        }
        Ok(())
    }

    fn skip_blanks(&mut self) {
        loop {
            match self.byte(self.at) {
                b' ' | b'\t' | b'\r' | 0x0C => self.at += 1,
                b'\\' if self.byte(self.at + 1) == b'\n' => self.at += 2,
                _ => return,
            }
        }
    }

    fn skip_after_semicolon(&mut self) {
        self.skip_blanks();
        self.starts_line = match self.byte(self.at) {
            b'\n' => {
                self.at += 1;
                true
            }
            0 => true,
            _ => false,
        };
    }
}
