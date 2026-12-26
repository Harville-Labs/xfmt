pub(crate) mod component;
mod jsx;
mod lua;
mod yaml;

use memchr::{memchr, memchr2, memchr3, memmem};

use crate::{Block, Grammar, Quote, Syntax};

const MAX_INTERPOLATION_DEPTH: usize = 64;
const MAX_NUMBER_LENGTH: usize = 64;
const MAX_RAW_DELIMITER_LENGTH: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    LineComment,
    BlockComment,
    String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug)]
pub struct Scanner {
    syntax: &'static Syntax,
    starts: Vec<u8>,
    is_start: [bool; 256],
}

impl Scanner {
    pub fn new(syntax: &'static Syntax) -> Self {
        let mut starts: Vec<u8> = syntax
            .line_comments
            .iter()
            .copied()
            .chain(syntax.blocks.iter().map(|block| block.open))
            .chain(syntax.quotes.iter().map(|quote| quote.delimiter))
            .filter_map(|text| text.bytes().next())
            .collect();
        if syntax.grammar == Grammar::Rust {
            starts.push(b'\'');
        }
        if syntax.grammar.has_jsx() || syntax.grammar == Grammar::Hcl {
            starts.push(b'<');
        }
        starts.sort_unstable();
        starts.dedup();
        let mut is_start = [false; 256];
        for &byte in &starts {
            is_start[usize::from(byte)] = true;
        }
        Self {
            syntax,
            starts,
            is_start,
        }
    }

    pub fn scan(&self, source: &[u8], mut visit: impl FnMut(Span)) {
        if self.syntax.grammar == Grammar::Yaml {
            return yaml::comments(source, |start, end| {
                visit(Span {
                    kind: Kind::LineComment,
                    start,
                    end,
                });
            });
        }
        if matches!(self.syntax.grammar, Grammar::Lua(_)) {
            return lua::scan(source, visit);
        }
        let mut run = Run {
            scanner: self,
            source,
            visit,
            unclosed: Unclosed::default(),
            string_start: 0,
            jsx_depth: 0,
        };
        let mut at = 0;
        while let Some(start) = run.next_start(at) {
            at = run.step(start, 0);
        }
    }
}

#[derive(Default)]
struct Unclosed {
    single_until: usize,
    double_until: usize,
    regex_until: usize,
}

impl Unclosed {
    fn until(&mut self, opener: u8) -> &mut usize {
        match opener {
            b'/' => &mut self.regex_until,
            b'"' => &mut self.double_until,
            _ => &mut self.single_until,
        }
    }
}

struct Run<'a, V> {
    scanner: &'a Scanner,
    source: &'a [u8],
    visit: V,
    unclosed: Unclosed,
    string_start: usize,
    jsx_depth: usize,
}

impl<V: FnMut(Span)> Run<'_, V> {
    fn next_start(&self, at: usize) -> Option<usize> {
        let rest = self.source.get(at..)?;
        let offset = match *self.scanner.starts.as_slice() {
            [] => None,
            [a] => memchr(a, rest),
            [a, b] => memchr2(a, b, rest),
            [a, b, c] => memchr3(a, b, c, rest),
            _ => rest
                .iter()
                .position(|&byte| self.scanner.is_start[usize::from(byte)]),
        };
        offset.map(|offset| at + offset)
    }

    fn step(&mut self, start: usize, depth: usize) -> usize {
        let syntax = self.scanner.syntax;
        if let Some(block) = syntax
            .blocks
            .iter()
            .find(|block| self.at(start, block.open))
        {
            let end = self.block_end(start, block);
            return self.comment(Kind::BlockComment, start, end, depth);
        }
        if syntax.line_comments.iter().any(|open| self.at(start, open))
            && self.comment_can_start(start)
        {
            let end = self.line_end(start);
            return self.comment(Kind::LineComment, start, end, depth);
        }
        if depth == 0 {
            self.string_start = start;
        }
        if self.source[start] == b'<' && syntax.grammar.has_jsx() {
            return self.jsx_end(start, depth).unwrap_or(start + 1);
        }
        let string_end = match (syntax.grammar, self.source[start]) {
            (Grammar::Rust, b'\'') => self.rust_char_end(start),
            (Grammar::Rust, b'"') => self.rust_raw_end(start),
            (Grammar::C, b'"') => self.cpp_raw_end(start),
            (Grammar::C, b'\'') if self.is_digit_separator(start) => return start + 1,
            (Grammar::Hcl, b'<') => self.heredoc_end(start),
            (Grammar::EcmaScript(_), b'/') => self.regex_end(start),
            _ => None,
        };
        let string_end = string_end.or_else(|| {
            let quote = syntax
                .quotes
                .iter()
                .find(|quote| self.at(start, quote.delimiter))?;
            self.quote_end(start, quote, depth)
        });
        match string_end {
            Some(end) if depth == 0 => self.emit(Kind::String, self.string_start, end),
            Some(end) => end,
            None => start + 1,
        }
    }

    fn comment(&mut self, kind: Kind, start: usize, end: usize, depth: usize) -> usize {
        if depth > 0 {
            self.emit(Kind::String, self.string_start, start);
            self.string_start = end;
        }
        self.emit(kind, start, end)
    }

    fn emit(&mut self, kind: Kind, start: usize, end: usize) -> usize {
        let end = end.min(self.source.len());
        if start < end {
            (self.visit)(Span { kind, start, end });
        }
        end
    }

    fn at(&self, at: usize, text: &str) -> bool {
        self.source
            .get(at..)
            .is_some_and(|rest| rest.starts_with(text.as_bytes()))
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.source.get(at).copied()
    }

    fn find(&self, from: usize, text: &[u8]) -> Option<usize> {
        memmem::find(self.source.get(from..)?, text).map(|offset| from + offset)
    }

    fn line_end(&self, at: usize) -> usize {
        let end = memchr(b'\n', &self.source[at..]).map_or(self.source.len(), |n| at + n);
        if end > at && self.source[end - 1] == b'\r' {
            end - 1
        } else {
            end
        }
    }

    fn comment_can_start(&self, start: usize) -> bool {
        self.scanner.syntax.grammar != Grammar::WordStartComments
            || start == 0
            || matches!(
                self.source[start - 1],
                b' ' | b'\t' | b'\n' | b'\r' | b';' | b'(' | b')'
            )
    }

    fn block_end(&self, start: usize, block: &Block) -> usize {
        let mut at = start + block.open.len();
        let mut open = 1;
        while open > 0 {
            let Some(close) = self.find(at, block.close.as_bytes()) else {
                return self.source.len();
            };
            if block.nests {
                open += memmem::find_iter(&self.source[at..close], block.open.as_bytes()).count();
            }
            open -= 1;
            at = close + block.close.len();
        }
        at
    }

    fn quote_end(&mut self, start: usize, quote: &Quote, depth: usize) -> Option<usize> {
        let close = quote.delimiter.as_bytes()[0];
        if start < *self.unclosed.until(close) {
            return None;
        }
        let interpolation = self.interpolation(start, quote, depth);
        let mut at = start + quote.delimiter.len();
        while let Some(next) = self.next_in_string(at, close, quote, interpolation) {
            at = next;
            match self.source[at] {
                b'\\' if interpolation == Some("{") && self.byte(at + 1) == Some(b'{') => at += 1,
                b'\\' if quote.escapes => at += 2,
                b'\n' if !quote.multiline => return self.unclosed_line(close, at),
                _ if self.at(at, quote.delimiter) => return Some(at + quote.delimiter.len()),
                _ if interpolation == Some("{") && self.at(at, "{{") => at += 2,
                _ => match interpolation.filter(|open| self.at(at, open)) {
                    Some(open) => at = self.interpolation_end(at + open.len(), depth + 1),
                    None => at += 1,
                },
            }
        }
        if quote.multiline {
            Some(self.source.len())
        } else {
            self.unclosed_line(close, self.source.len())
        }
    }

    fn next_in_string(
        &self,
        at: usize,
        close: u8,
        quote: &Quote,
        interpolation: Option<&str>,
    ) -> Option<usize> {
        let rest = self.source.get(at..)?;
        let offset = match (interpolation, quote.escapes, quote.multiline) {
            (None, true, false) => memchr3(close, b'\\', b'\n', rest),
            (None, true, true) => memchr2(close, b'\\', rest),
            (None, false, false) => memchr2(close, b'\n', rest),
            (None, false, true) => memchr(close, rest),
            (Some(open), _, _) => rest.iter().position(|&byte| {
                byte == close
                    || byte == open.as_bytes()[0]
                    || (byte == b'\\' && quote.escapes)
                    || (byte == b'\n' && !quote.multiline)
            }),
        };
        offset.map(|offset| at + offset)
    }

    fn unclosed_line(&mut self, opener: u8, line_end: usize) -> Option<usize> {
        if !matches!(self.scanner.syntax.grammar, Grammar::EcmaScript(_)) {
            return Some(line_end);
        }
        *self.unclosed.until(opener) = line_end;
        None
    }

    fn interpolation(&self, start: usize, quote: &Quote, depth: usize) -> Option<&'static str> {
        if depth >= MAX_INTERPOLATION_DEPTH {
            return None;
        }
        match self.scanner.syntax.grammar {
            Grammar::EcmaScript(_) if quote.delimiter == "`" => Some("${"),
            Grammar::Python => self
                .word_before(start)
                .iter()
                .any(|byte| matches!(byte, b'f' | b'F' | b't' | b'T'))
                .then_some("{"),
            _ => None,
        }
    }

    fn interpolation_end(&mut self, from: usize, depth: usize) -> usize {
        let python = self.scanner.syntax.grammar == Grammar::Python;
        let mut brackets = 0usize;
        let mut at = from;
        while let Some(byte) = self.byte(at) {
            match byte {
                b'}' if brackets == 0 => return at + 1,
                b'(' | b'[' | b'{' => brackets += 1,
                b')' | b']' | b'}' => brackets = brackets.saturating_sub(1),
                b':' if python && brackets == 0 => return self.format_spec_end(at + 1, depth),
                _ if self.scanner.is_start[usize::from(byte)] => {
                    at = self.step(at, depth);
                    continue;
                }
                _ => {}
            }
            at += 1;
        }
        at
    }

    fn format_spec_end(&mut self, from: usize, depth: usize) -> usize {
        let mut at = from;
        while let Some(byte) = self.byte(at) {
            match byte {
                b'}' => return at + 1,
                b'{' if depth < MAX_INTERPOLATION_DEPTH => {
                    at = self.interpolation_end(at + 1, depth + 1);
                }
                _ => at += 1,
            }
        }
        at
    }

    fn word_before(&self, at: usize) -> &[u8] {
        let before = &self.source[..at];
        let start = before
            .iter()
            .rposition(|&byte| !is_word(byte))
            .map_or(0, |n| n + 1);
        let word = &before[start..];
        if word.len() <= 2 { word } else { &[] }
    }

    fn rust_char_end(&self, start: usize) -> Option<usize> {
        let first = self.byte(start + 1)?;
        if first == b'\\' {
            let close = memchr(b'\'', self.source.get(start + 3..)?)?;
            return Some(start + 3 + close + 1);
        }
        let width = match first {
            0..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            _ => 4,
        };
        (self.byte(start + 1 + width) == Some(b'\'')).then_some(start + width + 2)
    }

    fn rust_raw_end(&self, start: usize) -> Option<usize> {
        let before = &self.source[..start];
        let hashes = before
            .iter()
            .rev()
            .take_while(|&&byte| byte == b'#')
            .count();
        if !matches!(self.word_before(start - hashes), b"r" | b"br" | b"cr") {
            return None;
        }
        let mut at = start + 1;
        while let Some(quote) = self.find(at, b"\"") {
            let tail = &self.source[quote + 1..];
            if tail.len() >= hashes && tail[..hashes].iter().all(|&byte| byte == b'#') {
                return Some(quote + 1 + hashes);
            }
            at = quote + 1;
        }
        Some(self.source.len())
    }

    fn cpp_raw_end(&self, start: usize) -> Option<usize> {
        let before = &self.source[..start];
        let word = before
            .iter()
            .rposition(|&byte| !is_word(byte))
            .map_or(0, |n| n + 1);
        if !matches!(&before[word..], b"R" | b"LR" | b"uR" | b"UR" | b"u8R") {
            return None;
        }
        let delimiter = self.source.get(start + 1..)?;
        let length = delimiter
            .iter()
            .take(MAX_RAW_DELIMITER_LENGTH + 1)
            .position(|&byte| byte == b'(')?;
        let open = start + 1 + length;
        let close = [b")", &self.source[start + 1..open], b"\""].concat();
        Some(
            self.find(open, &close)
                .map_or(self.source.len(), |end| end + close.len()),
        )
    }

    fn heredoc_end(&self, start: usize) -> Option<usize> {
        let line_end = self.line_end(start);
        let opener = self.source[start..line_end].strip_prefix(b"<<")?;
        let name = opener.strip_prefix(b"-").unwrap_or(opener).trim_ascii_end();
        if name.is_empty() || !name.iter().copied().all(is_word) {
            return None;
        }
        let mut at = line_end;
        while let Some(newline) = self.find(at, b"\n") {
            at = self.line_end(newline + 1);
            if self.source[newline + 1..at].trim_ascii() == name {
                return Some(at);
            }
        }
        Some(self.source.len())
    }

    fn is_digit_separator(&self, start: usize) -> bool {
        let before = &self.source[start.saturating_sub(MAX_NUMBER_LENGTH)..start];
        let number = before
            .iter()
            .rposition(|&byte| !is_word(byte) && byte != b'\'')
            .map_or(0, |n| n + 1);
        before.get(number).is_some_and(u8::is_ascii_digit)
    }

    fn regex_end(&mut self, start: usize) -> Option<usize> {
        if start < self.unclosed.regex_until || !self.regex_can_start(start) {
            return None;
        }
        let mut in_class = false;
        let mut at = start + 1;
        while let Some(byte) = self.byte(at) {
            match byte {
                b'\n' => return self.unclosed_line(b'/', at),
                b'\\' => at += 1,
                b'[' => in_class = true,
                b']' => in_class = false,
                b'/' if !in_class => return Some(at + 1),
                _ => {}
            }
            at += 1;
        }
        self.unclosed_line(b'/', self.source.len())
    }

    fn regex_can_start(&self, start: usize) -> bool {
        let before = self.source[..start].trim_ascii_end();
        let Some(&last) = before.last() else {
            return true;
        };
        if !is_word(last) {
            return !matches!(last, b')' | b']' | b'}' | b'"' | b'\'' | b'`' | b'<');
        }
        let word = before
            .iter()
            .rposition(|&byte| !is_word(byte))
            .map_or(0, |n| n + 1);
        matches!(
            &before[word..],
            b"return"
                | b"typeof"
                | b"case"
                | b"in"
                | b"of"
                | b"delete"
                | b"void"
                | b"throw"
                | b"new"
                | b"do"
                | b"else"
                | b"instanceof"
                | b"yield"
                | b"await"
        )
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}
