use std::{cell::Cell, ops::Range};

use memchr::{memchr, memmem, memrchr};
use xfmt_syntax::{Kind, Span};

use crate::{comment, fix::Edit};

const OFF: &[&[u8]] = &[
    b"fmt: off",
    b"fmt:off",
    b"yapf: disable",
    b"isort: off",
    b"isort:off",
    b"isort: skip_file",
    b"isort:skip_file",
];
const ON: &[&[u8]] = &[
    b"fmt: on",
    b"fmt:on",
    b"yapf: enable",
    b"isort: on",
    b"isort:on",
];
const SKIP: &[&[u8]] = &[
    b"fmt: skip",
    b"fmt:skip",
    b"isort",
    b"prettier-ignore",
    b"biome-ignore format",
    b"biome-ignore-all",
    b"biome-ignore assist",
];

/// The line that was looked up last, so that many lookups in one long line stay cheap.
pub(crate) type LastLine = Cell<Option<(usize, usize)>>;

/// The source of a file and where its comments are.
#[derive(Clone, Copy)]
pub(crate) struct Text<'a> {
    pub(crate) source: &'a [u8],
    pub(crate) spans: &'a [Span],
    pub(crate) line: &'a LastLine,
}

impl<'a> Text<'a> {
    pub(crate) fn slice(&self, range: Range<usize>) -> &'a str {
        std::str::from_utf8(&self.source[range]).unwrap_or_default()
    }

    /// The comments that start in a range.
    pub(crate) fn comments(&self, range: Range<usize>) -> impl Iterator<Item = &'a Span> + use<'a> {
        let first = self.spans.partition_point(|span| span.start < range.start);
        self.spans[first..]
            .iter()
            .take_while(move |span| span.start < range.end)
            .filter(|span| span.kind != Kind::String)
    }

    pub(crate) fn has_comment(&self, range: Range<usize>) -> bool {
        self.comments(range).next().is_some()
    }

    pub(crate) fn line_start(&self, at: usize) -> usize {
        self.line_around(at).0
    }

    /// The end of a line, before its line break.
    pub(crate) fn line_end(&self, at: usize) -> usize {
        self.line_around(at).1
    }

    fn line_around(&self, at: usize) -> (usize, usize) {
        if let Some((start, end)) = self.line.get()
            && start <= at
            && at <= end
        {
            return (start, end);
        }
        let start = memrchr(b'\n', &self.source[..at]).map_or(0, |newline| newline + 1);
        let end = memchr(b'\n', &self.source[at..]).map_or(self.source.len(), |rest| at + rest);
        self.line.set(Some((start, end)));
        (start, end)
    }

    pub(crate) fn next_line(&self, at: usize) -> usize {
        (self.line_end(at) + 1).min(self.source.len())
    }

    pub(crate) fn is_blank(&self, range: Range<usize>) -> bool {
        self.source[range].iter().all(u8::is_ascii_whitespace)
    }

    pub(crate) fn has_blank_line(&self, range: Range<usize>) -> bool {
        let mut newlines = 0;
        self.source[range].iter().any(|&byte| {
            if byte == b'\n' {
                newlines += 1;
            } else if !byte.is_ascii_whitespace() {
                newlines = 0;
            }
            newlines > 1
        })
    }

    /// Where the comments start that lie directly above a line, with no blank line in between.
    pub(crate) fn start_of_comments_above(&self, line: usize) -> usize {
        let mut start = line;
        let before = self.spans.partition_point(|span| span.start < line);
        for span in self.spans[..before].iter().rev() {
            let first = self.line_start(span.start);
            let is_directly_above = span.kind != Kind::String
                && self.next_line(span.end.saturating_sub(1).max(span.start)) == start
                && self.is_blank(first..span.start);
            if !is_directly_above {
                break;
            }
            start = first;
        }
        start
    }

    /// Whether a comment belongs to a statement: in it, after it, or directly above it unless that
    /// is the header of the file.
    pub(crate) fn is_explained(&self, statement: Range<usize>) -> bool {
        let line = self.line_start(statement.start);
        let above = self.start_of_comments_above(line);
        (above < line && !self.is_blank(0..above))
            || self.has_comment(statement.start..self.line_end(statement.end))
    }

    /// Whether a comment silences a linter on the lines of a statement or just above them.
    pub(crate) fn is_suppressed(&self, statement: Range<usize>) -> bool {
        let line = self.line_start(statement.start);
        let above = if self.is_blank(line..statement.start) {
            self.start_of_comments_above(line)
        } else {
            statement.start
        };
        self.comments(above..self.line_end(statement.end))
            .any(|span| comment::silences(self.slice(span.start..span.end)))
    }

    /// Deletes some members of a list that is separated by commas and lies in `list`. A member
    /// stays if a comment belongs to it.
    pub(crate) fn delete_members(
        &self,
        list: &Range<usize>,
        members: &[Range<usize>],
        is_deleted: &[bool],
        edits: &mut Vec<Edit>,
    ) {
        let mut at = 0;
        while at < members.len() {
            let first = at;
            while at < members.len() && is_deleted[at] {
                at += 1;
            }
            if at == first {
                at += 1;
                continue;
            }
            let before = first.checked_sub(1).map(|previous| members[previous].end);
            let after = members.get(at).map(|next| next.start);
            let own = members[first].start..members[at - 1].end;
            if let Some(range) = self.members_to_delete(list, before, own, after) {
                edits.push(Edit::delete(range.start, range.end));
            }
        }
    }

    fn members_to_delete(
        &self,
        list: &Range<usize>,
        before: Option<usize>,
        own: Range<usize>,
        after: Option<usize>,
    ) -> Option<Range<usize>> {
        let gap_before = before.unwrap_or(list.start)..own.start;
        let gap_after = own.end..after.unwrap_or(list.end);
        let newline = |gap: &Range<usize>| {
            memchr(b'\n', &self.source[gap.clone()]).map(|length| gap.start + length)
        };
        let above = newline(&gap_before).unwrap_or(gap_before.start)..own.start;
        let line_end = newline(&gap_after).unwrap_or(gap_after.end);
        if [above, own.clone(), own.end..line_end]
            .into_iter()
            .any(|range| self.has_comment(range))
        {
            return None;
        }
        if let Some(next) = after {
            let end = if self.has_comment(gap_after) {
                line_end
            } else {
                next
            };
            return Some(own.start..end);
        }
        if !self.has_comment(gap_before) {
            return Some(before?..own.end);
        }
        let rest = &self.source[gap_after];
        let gap = rest
            .iter()
            .take_while(|byte| byte.is_ascii_whitespace())
            .count();
        let comma = if rest.get(gap) == Some(&b',') {
            gap + 1
        } else {
            0
        };
        Some(own.start..own.end + comma)
    }
}

/// The parts of a file that a comment asks to leave as they are written, in order.
pub(crate) struct Kept(Vec<Range<usize>>);

impl Kept {
    pub(crate) fn read(text: &Text) -> Self {
        let mut kept = Self(Vec::new());
        let mut off = None;
        let mut skipped: Option<Range<usize>> = None;
        for span in text.comments(0..text.source.len()) {
            let comment = &text.source[span.start..span.end];
            let has = |markers: &[&[u8]]| {
                markers
                    .iter()
                    .any(|marker| memmem::find(comment, marker).is_some())
            };
            let next_code = text.source[span.end..]
                .iter()
                .position(|byte| !byte.is_ascii_whitespace())
                .map_or(span.end, |gap| span.end + gap);
            if let Some(range) = skipped.take_if(|range| range.end != span.start) {
                kept.add(range.start..text.line_end(range.end));
            }
            if has(OFF) {
                off.get_or_insert(span.start);
            } else if has(ON) {
                if let Some(start) = off.take() {
                    kept.add(start..span.end);
                }
            } else if let Some(range) = &mut skipped {
                range.end = next_code;
            } else if has(SKIP) {
                skipped = Some(text.line_start(span.start)..next_code);
            }
        }
        if let Some(range) = skipped {
            kept.add(range.start..text.line_end(range.end));
        }
        if let Some(start) = off {
            kept.add(start..text.source.len());
        }
        kept
    }

    fn add(&mut self, mut range: Range<usize>) {
        while let Some(last) = self.0.pop_if(|last| last.end >= range.start) {
            range = last.start.min(range.start)..last.end.max(range.end);
        }
        self.0.push(range);
    }

    pub(crate) fn overlaps(&self, range: &Range<usize>) -> bool {
        let next = self.0.partition_point(|kept| kept.end <= range.start);
        self.0.get(next).is_some_and(|kept| kept.start < range.end)
    }
}

#[cfg(test)]
mod tests {
    use xfmt_syntax::{Scanner, for_path};

    use super::{Kept, LastLine, Text};

    fn is_kept(source: &str, code: &str) -> bool {
        let (_, syntax) = for_path("a.py".as_ref()).unwrap();
        let mut spans = Vec::new();
        Scanner::new(syntax).scan(source.as_bytes(), |span| spans.push(span));
        let text = Text {
            source: source.as_bytes(),
            spans: &spans,
            line: &LastLine::default(),
        };
        let start = source.find(code).unwrap();
        Kept::read(&text).overlaps(&(start..start + code.len()))
    }

    #[test]
    fn code_between_off_and_on_is_kept() {
        let source = "a = 1\n# fmt: off\nb = 1\n# fmt: on\nc = 1\n";
        assert!(is_kept(source, "b = 1"));
        assert!(!is_kept(source, "a = 1") && !is_kept(source, "c = 1"));
        assert!(is_kept("a = 1\n# fmt: off\nb = 1\n", "b = 1"));
    }

    #[test]
    fn a_skip_marker_keeps_its_own_line_or_the_next() {
        let source = "a = 1  # fmt: skip\nb = 1\nc = 1\n";
        assert!(is_kept(source, "a = 1") && !is_kept(source, "c = 1"));
        let above = "a = 1\n# isort: split\n# why\nb = 1\nc = 1\n";
        assert!(is_kept(above, "b = 1"));
        assert!(!is_kept(above, "a = 1") && !is_kept(above, "c = 1"));
    }
}
