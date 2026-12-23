use std::iter::Peekable;

use crate::{code::word, comment, fix::Edit};

use super::{
    Analysis,
    imports::ImportStatement,
    order::{Key, Name},
};

/// The widest statement with a comment that stays on one line, unless lines have to be shorter.
const WIDEST_WITH_COMMENT: usize = 88;

/// A name in a `from` statement, with the comments around it.
struct Import<'a> {
    name: Name<'a>,
    above: Vec<&'a str>,
    beside: Option<&'a str>,
    below: Vec<&'a str>,
}

/// A statement to write.
struct Entry<'a> {
    key: Key<'a>,
    names: Vec<Import<'a>>,
    above: Vec<&'a str>,
    /// The comment after an opening bracket, or at the end of a statement on one line.
    beside: Option<&'a str>,
    /// The comment after a closing bracket.
    after: Option<&'a str>,
    has_comma: bool,
    index: usize,
}

impl<'a> Import<'a> {
    fn absorb(&mut self, other: &mut Self) {
        self.above.append(&mut other.above);
        self.below.append(&mut other.below);
        keep_comment(&mut self.beside, &mut self.above, other.beside);
    }

    fn comments(&self) -> usize {
        self.above.len() + self.below.len() + usize::from(self.beside.is_some())
    }
}

impl Entry<'_> {
    fn absorb(&mut self, other: &mut Self) {
        self.above.append(&mut other.above);
        self.names.append(&mut other.names);
        self.has_comma |= other.has_comma;
        self.index = self.index.min(other.index);
        keep_comment(&mut self.beside, &mut self.above, other.beside);
        keep_comment(&mut self.after, &mut self.above, other.after);
    }

    fn has_statement_comment(&self) -> bool {
        self.key.first_name.is_some() && (self.beside.is_some() || self.after.is_some())
    }

    fn can_join(&self, other: &Self) -> bool {
        self.key == other.key && self.key.first_name.is_none_or(|name| name.alias.is_some())
            || self.key.shares_module(&other.key)
                && !self.has_statement_comment()
                && !other.has_statement_comment()
    }

    fn sort_names(&mut self) {
        self.names.sort_by_key(|import| import.name);
        self.names.dedup_by(|next, kept| {
            let is_same = next.name == kept.name;
            if is_same {
                kept.absorb(next);
            }
            is_same
        });
        self.key.first_name = self.names.first().map(|import| import.name);
    }

    fn write(&self, indent: &str, line_width: usize, out: &mut String) {
        for comment in &self.above {
            push_line(out, &[indent, comment]);
        }
        out.push_str(indent);
        if self.names.is_empty() {
            out.push_str("import ");
            out.push_str(self.key.module);
            push_alias(out, self.key.alias);
            push_comments(out, self.beside);
            out.push('\n');
            return;
        }
        out.push_str("from ");
        out.push_str(&".".repeat(self.key.level));
        out.push_str(self.key.module);
        out.push_str(" import ");
        let on_names: usize = self.names.iter().map(Import::comments).sum();
        let on_statement = [self.beside, self.after].iter().flatten().count();
        let has_one_place = on_names == 0 || (self.names.len() == 1 && on_statement == 0);
        let is_wide =
            on_names + on_statement > 0 && self.width(indent) > line_width.min(WIDEST_WITH_COMMENT);
        if self.has_comma || is_wide || on_names + on_statement > 1 || !has_one_place {
            self.write_list(indent, out);
            return;
        }
        for (index, import) in self.names.iter().enumerate() {
            out.push_str(if index > 0 { ", " } else { "" });
            out.push_str(import.name.name);
            push_alias(out, import.name.alias);
        }
        push_comments(out, self.beside.into_iter().chain(self.after));
        for import in &self.names {
            let comments = import.above.iter().copied().chain(import.beside);
            push_comments(out, comments.chain(import.below.iter().copied()));
        }
        out.push('\n');
    }

    /// The width of the statement on one line, without comments that turn off a linter.
    fn width(&self, indent: &str) -> usize {
        let names = self.names.iter().map(|import| {
            let alias = import
                .name
                .alias
                .map_or(0, |alias| " as ".len() + alias.len());
            import.name.name.len() + alias + ", ".len()
        });
        let on_names = self.names.iter().flat_map(|import| {
            let below = import.below.iter().copied();
            import
                .above
                .iter()
                .copied()
                .chain(import.beside)
                .chain(below)
        });
        let comments = on_names.chain(self.beside).chain(self.after);
        let comments = comments.filter(|comment| !comment::silences(comment));
        let module = self.key.level + self.key.module.len();
        indent.len() + "from  import ".len() + module + names.sum::<usize>() - ", ".len()
            + comments
                .map(|comment| "  ".len() + comment.len())
                .sum::<usize>()
    }

    fn write_list(&self, indent: &str, out: &mut String) {
        out.push('(');
        push_comments(out, self.beside);
        out.push('\n');
        for import in &self.names {
            for comment in &import.above {
                push_line(out, &[indent, "    ", comment]);
            }
            out.push_str(indent);
            out.push_str("    ");
            out.push_str(import.name.name);
            push_alias(out, import.name.alias);
            out.push(',');
            push_comments(out, import.beside);
            out.push('\n');
            for comment in &import.below {
                push_line(out, &[indent, "    ", comment]);
            }
        }
        out.push_str(indent);
        out.push(')');
        push_comments(out, self.after);
        out.push('\n');
    }
}

/// Keeps a comment in its slot, or above the import if the slot is taken.
fn keep_comment<'a>(
    slot: &mut Option<&'a str>,
    above: &mut Vec<&'a str>,
    comment: Option<&'a str>,
) {
    match (&slot, comment) {
        (Some(_), Some(comment)) => above.push(comment),
        (None, comment) => *slot = comment,
        (Some(_), None) => {}
    }
}

fn push_alias(out: &mut String, alias: Option<&str>) {
    if let Some(alias) = alias {
        out.push_str(" as ");
        out.push_str(alias);
    }
}

fn push_comments<'a>(out: &mut String, comments: impl IntoIterator<Item = &'a str>) {
    for comment in comments {
        out.push_str("  ");
        out.push_str(comment);
    }
}

fn push_line(out: &mut String, parts: &[&str]) {
    out.extend(parts.iter().copied());
    out.push('\n');
}

impl<'a> Analysis<'a> {
    pub(super) fn sorted_block(&mut self, block: &[ImportStatement]) -> Result<Edit, String> {
        let text = self.layout;
        let (first, last) = (block[0], block[block.len() - 1]);
        let first_line = text.line_start(self.range_of(&first).start);
        let end = text.line_end(self.range_of(&last).end);
        let above = text.start_of_comments_above(first_line);
        let is_attached = !text.is_blank(0..above)
            && !text
                .comments(above..first_line)
                .any(|span| comment::silences(text.slice(span.start..span.end)));
        let start = if is_attached { above } else { first_line };
        let mut entries = self.entries(block, start);
        if let Some(name) = conflict(&entries) {
            return Err(format!(
                "Imports are not sorted, and xfmt can't sort them because `{name}` is imported twice and the last one wins. Delete one."
            ));
        }
        entries.sort_by_key(|entry| {
            let is_commented = entry.has_statement_comment();
            let name = entry.key.first_name.filter(|name| name.alias.is_some());
            let module = (entry.key.level, entry.key.module, entry.key.alias);
            (
                entry.names.is_empty(),
                module,
                name,
                is_commented,
                entry.index,
            )
        });
        entries.dedup_by(|next, kept| {
            let is_same = kept.can_join(next);
            if is_same {
                kept.absorb(next);
            }
            is_same
        });
        for entry in &mut entries {
            entry.sort_names();
        }
        entries.sort_by_key(|entry| (entry.key, entry.index));
        let indent = text.slice(first_line..self.range_of(&first).start);
        let mut sorted = String::new();
        let mut previous = None;
        for entry in &entries {
            let is_first = previous.is_none();
            let has_header = is_first && above < start;
            let is_new_section = previous.is_some_and(|section| section != entry.key.section);
            if is_new_section || (!entry.above.is_empty() && (!is_first || has_header)) {
                sorted.push('\n');
            }
            entry.write(indent, self.limits.line_width, &mut sorted);
            previous = Some(entry.key.section);
        }
        sorted.pop();
        Ok(Edit::replace(start, end, sorted))
    }

    fn entries(&mut self, block: &[ImportStatement], start: usize) -> Vec<Entry<'a>> {
        let mut entries = Vec::new();
        let text = self.layout;
        let end = text.line_end(self.range_of(&block[block.len() - 1]).end);
        let comments = text
            .comments(start..end)
            .map(|span| (span.start, text.slice(span.start..span.end)));
        let mut comments = comments.peekable();
        for (index, statement) in block.iter().enumerate() {
            let range = self.range_of(statement);
            let above = take_before(&mut comments, range.start);
            let statement_end = text.line_end(range.end);
            let members = self.members(statement);
            if self.code(statement.first) != word::FROM {
                let mut above = Some(above);
                let mut beside = comments.next_if(|(at, _)| *at < statement_end);
                for member in members {
                    let Some(name) = self.imported_name(member.first, member.last + 1) else {
                        continue;
                    };
                    entries.push(Entry {
                        key: Key {
                            section: self.section(0, name.name, true),
                            level: 0,
                            module: name.name,
                            alias: name.alias,
                            first_name: None,
                        },
                        names: Vec::new(),
                        above: above.take().unwrap_or_default(),
                        beside: beside.take().map(|(_, comment)| comment),
                        after: None,
                        has_comma: false,
                        index,
                    });
                }
                continue;
            }
            let first_line = text.line_end(range.start);
            let ranges: Vec<_> = members
                .iter()
                .map(|member| self.member_range(member))
                .collect();
            let is_list =
                ranges.len() > 1 || ranges.first().is_some_and(|name| name.start > first_line);
            let beside = comments.next_if(|(at, _)| is_list && *at < first_line);
            let mut names = Vec::with_capacity(members.len());
            for (member, name_range) in members.iter().zip(&ranges) {
                let above = take_before(&mut comments, name_range.start);
                let line_end = text.line_end(name_range.end);
                let beside = comments.next_if(|(at, _)| *at < line_end);
                names.extend(
                    self.imported_name(member.first, member.last + 1)
                        .map(|name| Import {
                            name,
                            above,
                            beside: beside.map(|(_, comment)| comment),
                            below: Vec::new(),
                        }),
                );
            }
            let below = take_before(&mut comments, range.end);
            if let Some(last) = names.last_mut() {
                last.below = below;
            }
            let after = comments.next_if(|(at, _)| *at < statement_end);
            let (level, module) = self.module(statement);
            let plain = names
                .iter()
                .filter(|import| import.name.alias.is_none())
                .count();
            let has_comma =
                self.code(statement.end - 1).is(b')') && self.code(statement.end - 2).is(b',');
            let template = Key {
                section: self.section(level, module, true),
                level,
                module,
                alias: None,
                first_name: None,
            };
            let first = entries.len();
            let mut joined: Option<usize> = None;
            let is_split = plain < names.len() && names.len() > 1;
            for import in names {
                let is_plain = import.name.alias.is_none();
                if let Some(joined) = joined.filter(|_| is_plain) {
                    let entry: &mut Entry = &mut entries[joined];
                    entry.names.push(import);
                    continue;
                }
                if is_plain {
                    joined = Some(entries.len());
                }
                entries.push(Entry {
                    key: Key {
                        first_name: Some(import.name),
                        ..template
                    },
                    names: vec![import],
                    above: Vec::new(),
                    beside: None,
                    after: None,
                    has_comma: has_comma && (!is_split || (is_plain && plain > 1)),
                    index,
                });
            }
            if let Some(entry) = entries.get_mut(first) {
                entry.above = above;
                entry.beside = beside.map(|(_, comment)| comment);
                entry.after = after.map(|(_, comment)| comment);
            }
        }
        entries
    }
}

fn take_before<'a>(
    comments: &mut Peekable<impl Iterator<Item = (usize, &'a str)>>,
    end: usize,
) -> Vec<&'a str> {
    std::iter::from_fn(|| comments.next_if(|(at, _)| *at < end))
        .map(|(_, comment)| comment)
        .collect()
}

/// Finds a name that two different imports bind.
fn conflict<'a>(entries: &[Entry<'a>]) -> Option<&'a str> {
    let mut bound: Vec<_> = entries
        .iter()
        .flat_map(|entry| {
            let key = entry.key;
            let whole = entry.names.is_empty().then(|| match key.alias {
                Some(alias) => (alias, 0, key.module, ""),
                None => {
                    let base = key.module.split('.').next().unwrap_or_default();
                    (base, 0, base, "")
                }
            });
            whole
                .into_iter()
                .chain(entry.names.iter().map(move |import| {
                    let name = import.name;
                    (
                        name.alias.unwrap_or(name.name),
                        key.level,
                        key.module,
                        name.name,
                    )
                }))
        })
        .collect();
    bound.sort_unstable();
    bound
        .windows(2)
        .find(|pair| pair[0].0 == pair[1].0 && pair[0] != pair[1])
        .map(|pair| pair[0].0)
}
