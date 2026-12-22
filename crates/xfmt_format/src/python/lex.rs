use memchr::memchr;
use xfmt_layout::{Doc, display_width};
use xfmt_syntax::{Kind as SpanKind, Span};

use super::{
    head::Head,
    strings,
    token::{Comment, Kind, MULTILINE, TRIPLE, Token},
};
use crate::Unformattable;

const MAX_DEPTH: usize = 200;
const TAB: u32 = 8;

const OTHER: u8 = 0;
const WORD: u8 = 1;
const DIGIT: u8 = 2;
const BLANK: u8 = 3;
const QUOTE: u8 = 4;

static CLASS: [u8; 256] = classes();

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

pub(crate) struct Lexer<'a> {
    pub(crate) source: &'a [u8],
    pub(crate) at: usize,
    spans: &'a [Span],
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

    fn byte(&self, at: usize) -> u8 {
        self.source.get(at).copied().unwrap_or(0)
    }

    pub(crate) fn fail<T>(&self, at: usize, reason: &'static str) -> Result<T, Unformattable> {
        Err(Unformattable { offset: at, reason })
    }

    /// Reads the next unit. Returns false when only comments were left, which are in `leading`.
    pub(crate) fn next(&mut self, unit: &mut Unit, doc: &mut Doc) -> Result<bool, Unformattable> {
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
        if self.starts_line && !self.leading(unit)? {
            return Ok(false);
        }
        self.tokens(unit, doc)?;
        if unit.tokens.is_empty() {
            return self.fail(
                self.at.min(self.source.len()),
                "a statement is missing here",
            );
        }
        Ok(true)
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
        if self.at >= self.source.len() {
            return Ok(false);
        }
        Ok(true)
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

    fn span_at(&mut self, at: usize) -> Option<Span> {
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
                    0 if start >= self.source.len() => {
                        if let Some(&open) = self.opens.last() {
                            let open = unit.tokens[open as usize].start;
                            return self.fail(open as usize, "this bracket is never closed");
                        }
                        self.starts_line = true;
                        return Ok(());
                    }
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
                    _ => {
                        self.operator(unit, byte)?;
                        if byte == b':' && self.opens.is_empty() && unit.head.is_compound() {
                            if lambdas > 0 {
                                lambdas -= 1;
                            } else if unit.kind(unit.tokens.len() - 1) == Kind::Colon {
                                if !self.is_annotated_name(unit) {
                                    return self.header_end(unit);
                                }
                                unit.head = Head::Expression;
                            }
                        }
                    }
                },
            }
            newlines = 0;
            line = 0;
        }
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

    fn push(&mut self, unit: &mut Unit, kind: Kind, start: usize, end: usize) {
        self.at = end;
        unit.tokens.push(Token {
            kind,
            flags: 0,
            space: false,
            scratch: false,
            start: start as u32,
            end: end as u32,
            text_start: start as u32,
            text_end: end as u32,
            width: (end - start) as u32,
            pair: 0,
        });
    }

    fn word(&mut self, unit: &mut Unit, doc: &mut Doc) -> Result<(), Unformattable> {
        let start = self.at;
        let length = self.source[start..]
            .iter()
            .position(|&byte| !matches!(CLASS[usize::from(byte)], WORD | DIGIT))
            .unwrap_or(self.source.len() - start);
        let end = start + length;
        let word = &self.source[start..end];
        if length <= 2 && CLASS[usize::from(self.byte(end))] == QUOTE {
            self.at = end;
            return self.string(unit, doc, start);
        }
        let kind = keyword(word);
        self.push(unit, kind, start, end);
        if unit.tokens.len() == 1 {
            unit.head = Head::of(word);
        } else if unit.tokens.len() == 2 && unit.head == Head::Async {
            unit.head = Head::of(word);
        }
        if kind == Kind::Name && !word.is_ascii() {
            let last = unit.tokens.len() - 1;
            unit.tokens[last].width = display_width(word) as u32;
        }
        Ok(())
    }

    fn number(&mut self, unit: &mut Unit, doc: &mut Doc) {
        let start = self.at;
        let mut end = start + 1;
        loop {
            let byte = self.byte(end);
            let sign = matches!(byte, b'+' | b'-')
                && matches!(self.source[end - 1], b'e' | b'E')
                && !matches!(self.byte(start + 1), b'x' | b'X');
            if matches!(CLASS[usize::from(byte)], WORD | DIGIT) || byte == b'.' || sign {
                end += 1;
            } else {
                break;
            }
        }
        self.push(unit, Kind::Number, start, end);
        let text = &self.source[start..end];
        let ends_in_dot = text[text.len() - 1] == b'.';
        if text[0] == b'.' || ends_in_dot || text.iter().any(u8::is_ascii_alphabetic) {
            strings::normalize_number(text, unit, doc);
        }
    }

    fn string(
        &mut self,
        unit: &mut Unit,
        doc: &mut Doc,
        start: usize,
    ) -> Result<(), Unformattable> {
        let quote = self.at;
        let Some(first) = self.span_at(quote) else {
            return self.fail(quote, "a string starts where none was expected");
        };
        let end = first.end;
        if let [next, after, ..] = self.spans
            && next.start == end
            && next.kind != SpanKind::String
            && after.start == next.end
        {
            return self.fail(next.start, "a comment is inside an f-string");
        }
        let text = &self.source[quote..end];
        let triple = text.len() >= 6 && text[1] == text[0] && text[2] == text[0];
        let marks = if triple { 3 } else { 1 };
        if text.len() < 2 * marks || text[text.len() - marks..].iter().any(|&b| b != text[0]) {
            return self.fail(quote, "this string is never closed");
        }
        self.push(unit, Kind::String, start, end);
        let last = unit.tokens.len() - 1;
        let token = &mut unit.tokens[last];
        if triple {
            token.flags |= TRIPLE;
        }
        strings::normalize(self.source, quote - start, marks, token, doc)?;
        let bytes = doc.bytes(self.source, token.text());
        if memchr(b'\n', bytes).is_some() {
            token.flags |= MULTILINE;
        } else {
            token.width = display_width(bytes) as u32;
        }
        Ok(())
    }

    fn operator(&mut self, unit: &mut Unit, byte: u8) -> Result<(), Unformattable> {
        let start = self.at;
        let second = self.byte(start + 1);
        let third = self.byte(start + 2);
        let (kind, length) = match (byte, second, third) {
            (b'(', ..) => (Kind::OpenParen, 1),
            (b'[', ..) => (Kind::OpenBracket, 1),
            (b'{', ..) => (Kind::OpenBrace, 1),
            (b')', ..) => (Kind::CloseParen, 1),
            (b']', ..) => (Kind::CloseBracket, 1),
            (b'}', ..) => (Kind::CloseBrace, 1),
            (b',', ..) => (Kind::Comma, 1),
            (b':', b'=', _) => (Kind::Walrus, 2),
            (b':', ..) => (Kind::Colon, 1),
            (b'.', b'.', b'.') => (Kind::Ellipsis, 3),
            (b'.', ..) => (Kind::Dot, 1),
            (b'=', b'=', _) | (b'!' | b'<' | b'>', b'=', _) => (Kind::Compare, 2),
            (b'=', ..) => (Kind::Assign, 1),
            (b'-', b'>', _) => (Kind::Arrow, 2),
            (b'*', b'*', b'=') | (b'/', b'/', b'=') | (b'<', b'<', b'=') | (b'>', b'>', b'=') => {
                (Kind::AugmentedAssign, 3)
            }
            (b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^' | b'@', b'=', _) => {
                (Kind::AugmentedAssign, 2)
            }
            (b'*', b'*', _) => (Kind::DoubleStar, 2),
            (b'*', ..) => (Kind::Star, 1),
            (b'/', b'/', _) => (Kind::DoubleSlash, 2),
            (b'/', ..) => (Kind::Slash, 1),
            (b'<', b'<', _) | (b'>', b'>', _) => (Kind::Shift, 2),
            (b'<' | b'>', ..) => (Kind::Compare, 1),
            (b'+', ..) => (Kind::Plus, 1),
            (b'-', ..) => (Kind::Minus, 1),
            (b'~', ..) => (Kind::Tilde, 1),
            (b'%', ..) => (Kind::Percent, 1),
            (b'&', ..) => (Kind::Ampersand, 1),
            (b'|', ..) => (Kind::Pipe, 1),
            (b'^', ..) => (Kind::Caret, 1),
            (b'@', ..) => (Kind::At, 1),
            _ => return self.fail(start, "this character is not valid Python here"),
        };
        if unit.tokens.is_empty() && kind == Kind::At {
            unit.head = Head::Decorator;
        }
        let index = unit.tokens.len() as u32;
        self.push(unit, kind, start, start + length);
        if kind.opens() {
            if self.opens.len() >= MAX_DEPTH {
                return self.fail(start, "brackets are nested too deeply");
            }
            self.opens.push(index);
        } else if kind.closes() {
            let Some(open) = self.opens.pop() else {
                return self.fail(start, "this bracket closes nothing");
            };
            let opened = unit.tokens[open as usize].kind;
            let matches = matches!(
                (opened, kind),
                (Kind::OpenParen, Kind::CloseParen)
                    | (Kind::OpenBracket, Kind::CloseBracket)
                    | (Kind::OpenBrace, Kind::CloseBrace)
            );
            if !matches {
                return self.fail(start, "this bracket closes a different kind of bracket");
            }
            unit.tokens[open as usize].pair = index;
            unit.tokens[index as usize].pair = open;
        }
        Ok(())
    }
}

fn keyword(word: &[u8]) -> Kind {
    match word {
        b"and" => Kind::And,
        b"or" => Kind::Or,
        b"not" => Kind::Not,
        b"in" => Kind::In,
        b"is" => Kind::Is,
        b"if" => Kind::If,
        b"else" => Kind::Else,
        b"for" => Kind::For,
        b"as" => Kind::As,
        b"from" => Kind::From,
        b"import" => Kind::Import,
        b"lambda" => Kind::Lambda,
        b"yield" => Kind::Yield,
        b"await" => Kind::Await,
        b"async" => Kind::Async,
        b"elif" | b"while" | b"with" | b"def" | b"class" | b"return" | b"raise" | b"assert"
        | b"del" | b"global" | b"nonlocal" | b"pass" | b"break" | b"continue" | b"try"
        | b"except" | b"finally" => Kind::Keyword,
        _ => Kind::Name,
    }
}
