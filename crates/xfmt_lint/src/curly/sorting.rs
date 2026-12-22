use std::ops::Range;

use xfmt_syntax::Kind;

use crate::{
    Rule,
    fix::{Edit, Fix},
    text::Kept,
};

use super::{
    Analysis,
    imports::{Import, Specifier},
    order::{Form, Key, compare_names},
};

/// Comments that speak about the line below them and not about the file.
const NEXT_LINE: &[&str] = &[
    "-next-line",
    "@ts-expect-error",
    "@ts-ignore",
    "biome-ignore ",
    "prettier-ignore",
];
const UNSORTED: &str = "Imports are not sorted. Run `xfmt` to sort them.";

/// An import to write.
struct Entry<'a> {
    key: Key<'a>,
    import: Import,
    /// Its place among the imports that are sorted with it.
    index: usize,
    /// Its lines, with the comments directly above.
    lines: Range<usize>,
    can_merge: bool,
    merged: Option<Merged<'a>>,
}

/// The parts of imports that became one.
#[derive(Default)]
struct Merged<'a> {
    default: Option<&'a str>,
    namespace: Option<&'a str>,
    names: Option<Vec<Named<'a>>>,
}

/// A name between braces, with the comments that belong to it.
#[derive(Default)]
struct Named<'a> {
    text: &'a str,
    local: &'a str,
    above: Vec<&'a str>,
    beside: Option<&'a str>,
}

impl<'a> Merged<'a> {
    /// Adds the parts of another import, unless no single import can hold them all.
    fn absorb(&mut self, other: Self) -> bool {
        let is_clash = (self.default.is_some() && other.default.is_some())
            || (self.names.is_some() && other.namespace.is_some());
        if is_clash {
            return false;
        }
        self.default = self.default.or(other.default);
        self.namespace = self.namespace.or(other.namespace);
        match (&mut self.names, other.names) {
            (Some(names), Some(mut more)) => names.append(&mut more),
            (names, more) => *names = names.take().or(more),
        }
        true
    }

    fn write(&self, head: &str, tail: &str) -> String {
        let mut parts: Vec<String> = Vec::new();
        parts.extend(self.default.map(str::to_owned));
        parts.extend(self.namespace.map(|name| format!("* as {name}")));
        parts.extend(self.names.as_ref().map(|names| write_names(names)));
        format!("{head}{} from {tail}", parts.join(", "))
    }
}

fn write_names(names: &[Named]) -> String {
    let mut sorted: Vec<_> = names.iter().collect();
    sorted.sort_by(|left, right| compare_names(left.local, right.local));
    let has_comments = |name: &&&Named| !name.above.is_empty() || name.beside.is_some();
    if !sorted.iter().any(|name| has_comments(&name)) {
        let names: Vec<_> = sorted.iter().map(|name| name.text).collect();
        return format!("{{ {} }}", names.join(", "));
    }
    let mut out = "{\n".to_owned();
    for name in sorted {
        for comment in &name.above {
            out.push_str(comment);
            out.push('\n');
        }
        out.push_str(name.text);
        out.push(',');
        if let Some(comment) = name.beside {
            out.push(' ');
            out.push_str(comment);
        }
        out.push('\n');
    }
    out.push('}');
    out
}

impl<'a> Analysis<'a> {
    pub(super) fn check_import_order(&mut self) {
        let imports = std::mem::take(self.imports);
        let mut kept = None;
        let mut first = 0;
        while first < imports.len() {
            let mut end = first + 1;
            while end < imports.len() && self.follows(&imports[end - 1], &imports[end]) {
                end += 1;
            }
            let chunk = &imports[first..end];
            first = end;
            if chunk[0].is_bare() || self.is_sorted(chunk) {
                continue;
            }
            let kept = kept.get_or_insert_with(|| Kept::read(&self.input.layout));
            let edits = self.sort(chunk);
            let is_kept = edits
                .iter()
                .any(|edit| kept.overlaps(&(edit.start..edit.end)));
            if edits.is_empty() || is_kept {
                continue;
            }
            self.report(Rule::UnsortedImports, chunk[0].first, UNSORTED);
            if let Some(finding) = self.findings.last_mut() {
                finding.fix = Fix::new(edits);
            }
        }
        *self.imports = imports;
    }

    /// Whether an import can trade places with the one before it. Imports that may run code when
    /// they load, and comments that stand alone, keep others from moving past them.
    fn follows(&self, previous: &Import, next: &Import) -> bool {
        if previous.end != next.first
            || previous.is_bare()
            || next.is_bare()
            || !self.starts_line(next.first)
        {
            return false;
        }
        let layout = &self.input.layout;
        let start = self.import_range(previous).end;
        let end = self.tokens[next.first].start();
        !layout.has_comment(start..end) || {
            let line_end = layout.line_end(start);
            let above = layout.start_of_comments_above(layout.line_start(end));
            !layout.has_comment(line_end..above)
                && layout
                    .comments(start..line_end)
                    .all(|comment| comment.end <= line_end)
        }
    }

    fn is_sorted(&self, chunk: &[Import]) -> bool {
        let mut last: Option<&Import> = None;
        chunk.iter().all(|import| {
            let is_after = last.is_none_or(|last| {
                self.key(last) <= self.key(import) && !self.can_join(last, import)
            });
            last = Some(import);
            is_after && self.has_sorted_names(import)
        })
    }

    fn has_sorted_names(&self, import: &Import) -> bool {
        let Some((open, close)) = import.braces else {
            return true;
        };
        let mut previous: Option<&str> = None;
        (open + 1..close).all(|index| {
            let ends = self.code(index + 1).is(b',') || index + 1 == close;
            if !ends || self.code(index).is(b',') {
                return true;
            }
            let name = self.slice(index);
            let is_after = previous.is_none_or(|previous| compare_names(previous, name).is_le());
            previous = Some(name);
            is_after
        })
    }

    fn slice(&self, index: usize) -> &'a str {
        let token = self.tokens[index];
        self.input.layout.slice(token.start()..token.end())
    }

    fn key(&self, import: &Import) -> Key<'a> {
        let source = self.slice(import.source);
        let form = match (import.default, import.namespace, import.braces) {
            (_, Some(_), _) if import.is_type => Form::NamespaceType,
            (Some(_), _, _) if import.is_type => Form::DefaultType,
            _ if import.is_type => Form::NamedType,
            (Some(_), Some(_), _) => Form::DefaultNamespace,
            (None, Some(_), _) => Form::Namespace,
            (Some(_), None, Some(_)) => Form::DefaultNamed,
            (Some(_), None, None) => Form::Default,
            (None, None, _) => Form::Named,
        };
        Key {
            source: source.get(1..source.len() - 1).unwrap_or_default(),
            has_attributes: import.has_attributes,
            form,
        }
    }

    /// Whether the next import can become a part of this one without moving a comment.
    fn can_join(&self, import: &Import, next: &Import) -> bool {
        self.key(import).takes_in(&self.key(next))
            && self.is_plain(import)
            && self.is_plain(next)
            && !self.has_comment_above(next)
    }

    fn has_comment_above(&self, import: &Import) -> bool {
        let line = self
            .input
            .layout
            .line_start(self.import_range(import).start);
        self.input.layout.start_of_comments_above(line) < line
    }

    /// Whether the only comments in or after an import are those of names between braces.
    fn is_plain(&self, import: &Import) -> bool {
        let layout = &self.input.layout;
        let range = self.import_range(import);
        let end = layout.line_end(range.end);
        if !layout.has_comment(range.start..end) {
            return true;
        }
        let Some((open, close)) = import.braces else {
            return false;
        };
        !layout.has_comment(range.start..self.tokens[open].end())
            && !layout.has_comment(self.tokens[close].start()..end)
            && self.named(import).is_some()
    }

    /// Reads the names between braces, or returns `None` if a comment belongs to none of them.
    fn named(&self, import: &Import) -> Option<Vec<Named<'a>>> {
        let layout = &self.input.layout;
        let (open, close) = import.braces?;
        let mut names: Vec<Named> = Vec::new();
        let mut previous_end = self.tokens[open].end();
        let read = |range: Range<usize>| {
            layout
                .comments(range)
                .map(|span| (span.start, span.kind, layout.slice(span.start..span.end)))
        };
        let has_newline =
            |range: Range<usize>| memchr::memchr(b'\n', &layout.source[range]).is_some();
        for Specifier { first, last } in self.specifiers(import) {
            let range = self.tokens[first].start()..self.tokens[last].end();
            let mut above = Vec::new();
            for (start, kind, comment) in read(previous_end..range.start) {
                let has_line_break = has_newline(previous_end..start);
                match names.last_mut() {
                    Some(name) if !has_line_break && name.beside.is_none() => {
                        name.beside = Some(comment);
                    }
                    _ if has_line_break && kind == Kind::LineComment => above.push(comment),
                    _ => return None,
                }
            }
            if layout.has_comment(range.clone()) {
                return None;
            }
            previous_end = range.end;
            names.push(Named {
                text: layout.slice(range),
                local: self.slice(last),
                above,
                beside: None,
            });
        }
        for (start, _, comment) in read(previous_end..self.tokens[close].start()) {
            let has_line_break = has_newline(previous_end..start);
            let name = names.last_mut().filter(|name| name.beside.is_none());
            name.filter(|_| !has_line_break)?.beside = Some(comment);
        }
        Some(names)
    }

    /// Where the comments start that move with the import on a line. Those at the top of the file
    /// are its header, up to one that is about the next line.
    fn start_of_own_comments(&self, line: usize) -> usize {
        let layout = &self.input.layout;
        let above = layout.start_of_comments_above(line);
        if above > 0 {
            return above;
        }
        let is_about_next_line = |text: &str| NEXT_LINE.iter().any(|marker| text.contains(marker));
        layout
            .comments(0..line)
            .find(|span| is_about_next_line(layout.slice(span.start..span.end)))
            .map_or(line, |span| layout.line_start(span.start))
    }

    fn sort(&self, chunk: &[Import]) -> Vec<Edit> {
        let mut entries: Vec<Entry> = Vec::with_capacity(chunk.len());
        let layout = &self.input.layout;
        for (index, import) in chunk.iter().enumerate() {
            let range = self.import_range(import);
            let line = layout.line_start(range.start);
            let above = self.start_of_own_comments(line);
            entries.push(Entry {
                key: self.key(import),
                import: *import,
                index,
                lines: above..layout.line_end(range.end),
                can_merge: self.is_plain(import),
                merged: None,
            });
        }
        let ends_line =
            |import: &Import| import.end == self.tokens.len() || self.starts_line(import.end);
        if !chunk.last().is_some_and(ends_line) || !self.starts_line(chunk[0].first) {
            return Vec::new();
        }
        let lines: Vec<_> = entries.iter().map(|entry| entry.lines.clone()).collect();
        let is_commented: Vec<bool> = chunk
            .iter()
            .map(|import| self.has_comment_above(import))
            .collect();
        entries.sort_by_key(|entry| (entry.key, entry.index));
        for at in (1..entries.len()).rev() {
            let (before, after) = entries.split_at_mut(at);
            let (entry, next) = (&mut before[at - 1], &mut after[0]);
            let is_fitting = entry.key.takes_in(&next.key)
                && entry.can_merge
                && next.can_merge
                && !is_commented[next.index];
            if !is_fitting {
                continue;
            }
            let was_merged = next.merged.is_some();
            let merged = next.merged.take().or_else(|| self.parts(&next.import));
            let (Some(mut merged), Some(parts)) = (merged, self.parts(&entry.import)) else {
                continue;
            };
            if merged.absorb(parts) {
                entry.merged = Some(merged);
                next.lines = 0..0;
            } else if was_merged {
                next.merged = Some(merged);
            }
        }
        let is_moved = |(place, entry): (usize, &Entry)| {
            entry.index != place || entry.merged.is_some() || entry.lines.is_empty()
        };
        let first = entries.iter().enumerate().position(is_moved);
        let last = entries.iter().enumerate().rposition(is_moved);
        let (Some(first), Some(last)) = (first, last) else {
            return entries
                .iter()
                .filter_map(|entry| self.sorted_names(&entry.import))
                .collect();
        };
        let mut edits: Vec<Edit> = entries[..first]
            .iter()
            .chain(&entries[last + 1..])
            .filter_map(|entry| self.sorted_names(&entry.import))
            .collect();
        let mut start = lines[first].start;
        let mut sorted = String::new();
        if first > 0 {
            start = lines[first - 1].end;
            sorted.push('\n');
        } else if self.has_comment_above(&chunk[0]) && layout.start_of_comments_above(start) < start
        {
            sorted.push('\n');
        }
        for (place, entry) in entries.iter().enumerate().take(last + 1).skip(first) {
            if entry.lines.is_empty() {
                continue;
            }
            if place > first {
                sorted.push('\n');
                if entry.index == place && entry.merged.is_none() {
                    let gap = lines[place - 1].end..lines[place].start;
                    sorted.push_str(layout.slice(gap.start + 1..gap.end));
                }
            }
            sorted.push_str(&self.write(entry));
        }
        edits.push(Edit::replace(start, lines[last].end, sorted));
        edits
    }

    fn parts(&self, import: &Import) -> Option<Merged<'a>> {
        let names = match import.braces {
            Some(_) => Some(self.named(import)?),
            None => None,
        };
        Some(Merged {
            default: import.default.map(|name| self.slice(name)),
            namespace: import.namespace.map(|name| self.slice(name)),
            names,
        })
    }

    fn write(&self, entry: &Entry) -> String {
        let layout = &self.input.layout;
        let range = self.import_range(&entry.import);
        if let Some(merged) = &entry.merged {
            let keyword = if entry.import.is_type {
                "import type "
            } else {
                "import "
            };
            let head = layout.slice(entry.lines.start..range.start);
            let tail = layout.slice(self.tokens[entry.import.source].start()..range.end);
            return format!("{head}{}", merged.write(keyword, tail));
        }
        match self.sorted_names(&entry.import) {
            Some(edit) => {
                let before = layout.slice(entry.lines.start..edit.start);
                let after = layout.slice(edit.end..entry.lines.end);
                format!("{before}{}{after}", edit.text)
            }
            None => layout.slice(entry.lines.clone()).to_owned(),
        }
    }

    /// Sorts the names between the braces of one import.
    fn sorted_names(&self, import: &Import) -> Option<Edit> {
        if self.has_sorted_names(import) {
            return None;
        }
        let (open, close) = import.braces?;
        let names = write_names(&self.named(import)?);
        Some(Edit::replace(
            self.tokens[open].start(),
            self.tokens[close].end(),
            names,
        ))
    }
}
