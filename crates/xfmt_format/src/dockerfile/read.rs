use memchr::{memchr, memmem};

use super::words::words;
use crate::{TEMPLATE, Unformattable};

const NO_INSTRUCTION: &str = "a line starts with a word that is not a Dockerfile instruction";
const NO_MARKER: &str = "nothing ends this `<<` text. Its last line has to be the marker alone";
const DIRECTIVES: &[&[u8]] = &[b"syntax", b"escape", b"check"];

const KEYWORDS: &[&[u8]] = &[
    b"ADD",
    b"ARG",
    b"CMD",
    b"COPY",
    b"ENTRYPOINT",
    b"ENV",
    b"EXPOSE",
    b"FROM",
    b"HEALTHCHECK",
    b"LABEL",
    b"MAINTAINER",
    b"ONBUILD",
    b"RUN",
    b"SHELL",
    b"STOPSIGNAL",
    b"USER",
    b"VOLUME",
    b"WORKDIR",
];

/// Some bytes of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Range {
    pub start: usize,
    pub end: usize,
}

impl Range {
    pub fn of<'a>(&self, source: &'a [u8]) -> &'a [u8] {
        &source[self.start..self.end]
    }
}

/// A line of an instruction, without the `\` that continues it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub text: Range,
    /// Whether it is a comment between two lines, which isn't part of the instruction.
    pub is_comment: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instruction {
    /// The keyword in uppercase.
    pub keyword: &'static [u8],
    /// The lines. The first starts after the keyword.
    pub rows: Vec<Row>,
    /// Where the keyword is.
    pub start: usize,
    /// The heredocs that follow it, with their markers.
    pub body: Range,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Blank,
    Comment(Range),
    Instruction(Instruction),
}

/// What a Dockerfile says, line by line.
#[derive(Debug, Default)]
pub struct File {
    /// The byte that continues a line, `\` unless `# escape=` says otherwise.
    pub escape: u8,
    pub parts: Vec<Part>,
}

impl File {
    pub fn read(&mut self, source: &[u8]) -> Result<(), Unformattable> {
        self.parts.clear();
        let after_mark = source.strip_prefix(b"\xef\xbb\xbf").unwrap_or(source);
        let start = source.len() - after_mark.len();
        self.escape = escape(after_mark);
        let mut lines = Lines { source, at: start };
        while let Some(line) = lines.next() {
            let text = line.of(source);
            let trimmed = text.trim_ascii();
            if trimmed.is_empty() {
                self.parts.push(Part::Blank);
            } else if trimmed[0] == b'#' {
                self.parts.push(Part::Comment(trim(source, line)));
            } else {
                let instruction = self.instruction(source, &mut lines, line)?;
                self.parts.push(Part::Instruction(instruction));
            }
        }
        Ok(())
    }

    pub fn instructions(&self) -> impl Iterator<Item = &Instruction> {
        self.parts.iter().filter_map(|part| match part {
            Part::Instruction(instruction) => Some(instruction),
            _ => None,
        })
    }

    fn instruction(
        &self,
        source: &[u8],
        lines: &mut Lines,
        first: Range,
    ) -> Result<Instruction, Unformattable> {
        let start = trim(source, first).start;
        let word = source[start..first.end]
            .iter()
            .take_while(|byte| byte.is_ascii_alphabetic())
            .count();
        let (text, mut continues) = self.without_escape(source, first);
        let after = Range {
            start: (start + word).min(text.end),
            end: text.end,
        };
        let mut rows = vec![Row {
            text: after,
            is_comment: false,
        }];
        while continues && let Some(line) = lines.next() {
            let trimmed = line.of(source).trim_ascii();
            if trimmed.is_empty() {
                continue;
            }
            let is_comment = trimmed[0] == b'#';
            let text = if is_comment {
                trim(source, line)
            } else {
                let (text, has_next) = self.without_escape(source, line);
                continues = has_next;
                text
            };
            rows.push(Row { text, is_comment });
        }
        let name = source[start..start + word].to_ascii_uppercase();
        let keyword = KEYWORDS.iter().find(|&&keyword| keyword == name);
        let next = rows.iter().find_map(|row| row.text.of(source).first());
        let Some(&keyword) = keyword.filter(|_| next.is_none_or(u8::is_ascii_whitespace)) else {
            let is_template = [&b"{{"[..], b"{%", b"%%", b"<%"]
                .iter()
                .any(|open| memmem::find(source, open).is_some());
            return Err(Unformattable {
                offset: start,
                reason: if is_template {
                    TEMPLATE
                } else {
                    NO_INSTRUCTION
                },
            });
        };
        let mut instruction = Instruction {
            keyword,
            rows,
            start,
            body: Range::default(),
        };
        instruction.body = body(source, &instruction, lines)?;
        Ok(instruction)
    }

    /// Splits off the byte that continues a line, and the spaces after it.
    fn without_escape(&self, source: &[u8], line: Range) -> (Range, bool) {
        let text = line.of(source).trim_ascii_end();
        let continues = match *text {
            [.., before, last] => last == self.escape && before != self.escape,
            [last] => last == self.escape,
            [] => false,
        };
        let end = line.start + text.len() - usize::from(continues);
        (
            Range {
                start: line.start,
                end,
            },
            continues,
        )
    }
}

impl Instruction {
    /// Puts the lines together, as the build reads them.
    pub fn joined(&self, source: &[u8]) -> Vec<u8> {
        let rows = self.rows.iter().filter(|row| !row.is_comment);
        rows.flat_map(|row| row.text.of(source)).copied().collect()
    }

    /// Finds the place in the file of a byte of `joined`.
    pub fn locate(&self, joined: usize) -> usize {
        let mut left = joined;
        for row in self.rows.iter().filter(|row| !row.is_comment) {
            let length = row.text.end - row.text.start;
            if left < length {
                return row.text.start + left;
            }
            left -= length;
        }
        self.start
    }
}

struct Lines<'a> {
    source: &'a [u8],
    at: usize,
}

impl Lines<'_> {
    /// Returns the next line without its line break.
    fn next(&mut self) -> Option<Range> {
        let start = self.at;
        let rest = self.source.get(start..).filter(|rest| !rest.is_empty())?;
        let end = start + memchr(b'\n', rest).unwrap_or(rest.len());
        self.at = end + 1;
        Some(Range { start, end })
    }
}

fn trim(source: &[u8], line: Range) -> Range {
    let text = line.of(source);
    let start = line.end - text.trim_ascii_start().len();
    Range {
        start,
        end: start + text.trim_ascii().len(),
    }
}

/// Reads the `# escape=` setting, which only counts at the top of a file.
fn escape(source: &[u8]) -> u8 {
    source
        .split(|&byte| byte == b'\n')
        .map_while(directive)
        .find(|(name, _)| name.eq_ignore_ascii_case(b"escape"))
        .and_then(|(_, value)| value.first().copied())
        .filter(|&byte| byte == b'`')
        .unwrap_or(b'\\')
}

/// Returns the name and the value of a `# name=value` setting for the build.
pub(super) fn directive(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let text = line.strip_prefix(b"#")?.trim_ascii();
    let equal = memchr(b'=', text)?;
    let name = text[..equal].trim_ascii();
    let is_known = DIRECTIVES
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known));
    is_known.then(|| (name, text[equal + 1..].trim_ascii()))
}

fn body(
    source: &[u8],
    instruction: &Instruction,
    lines: &mut Lines,
) -> Result<Range, Unformattable> {
    let start = lines.at.min(source.len());
    let nothing = Range { start, end: start };
    let joined = instruction.joined(source);
    let has_marker = memmem::find(&joined, b"<<").is_some();
    let mut list = words(&joined).peekable();
    let mut keyword = instruction.keyword;
    if keyword == b"ONBUILD" {
        let inner = list.next().map(|word| word.to_ascii_uppercase());
        let mut known = KEYWORDS.iter();
        keyword = known
            .find(|&&keyword| Some(keyword) == inner.as_deref())
            .copied()
            .unwrap_or_default();
    }
    if !has_marker || !matches!(keyword, b"RUN" | b"COPY" | b"ADD") {
        return Ok(nothing);
    }
    let mut end = start;
    for (marker, strips_tabs) in list.filter_map(marker) {
        loop {
            let Some(line) = lines.next() else {
                return Err(Unformattable {
                    offset: instruction.start,
                    reason: NO_MARKER,
                });
            };
            let mut text = line.of(source);
            while strips_tabs && let Some(rest) = text.strip_prefix(b"\t") {
                text = rest;
            }
            if text == marker {
                end = line.end;
                break;
            }
        }
    }
    Ok(Range { start, end })
}

/// Reads `<<EOF` or `<<-"EOF"`. Returns the marker, and whether tabs may come before it.
fn marker(word: &[u8]) -> Option<(Vec<u8>, bool)> {
    let digits = word.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let rest = word[digits..].strip_prefix(b"<<")?;
    let strips_tabs = rest.first() == Some(&b'-');
    let name = &rest[usize::from(strips_tabs)..];
    if name.is_empty() || memchr(b'<', name).is_some() {
        return None;
    }
    let is_quote = |byte: &u8| matches!(byte, b'"' | b'\'');
    let plain = name.iter().filter(|byte| !is_quote(byte)).copied();
    Some((plain.collect(), strips_tabs))
}
