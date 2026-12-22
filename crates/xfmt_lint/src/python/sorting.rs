use crate::{Finding, Rule, code::word, fix::Fix, text::Kept};

use super::{
    Analysis,
    imports::ImportStatement,
    order::{Key, Name, Section},
    stdlib,
};

const UNSORTED: &str = "Imports are not sorted. Run `xfmt` to sort them.";
const SHARED_LINE: &str = "Imports are not sorted, and xfmt can't sort them because they share a line with other code. Give each import a line.";

impl<'a> Analysis<'a> {
    pub(super) fn check_import_order(&mut self) {
        let imports = std::mem::take(self.imports);
        let follows = |left: &ImportStatement, right: &ImportStatement| {
            left.next == right.first
                && left.block == right.block
                && !self.is_star(left)
                && !self.is_star(right)
        };
        let blocks: Vec<_> = imports.chunk_by(follows).collect();
        let mut kept = None;
        for block in blocks {
            if self.is_sorted(block) {
                continue;
            }
            let kept = kept.get_or_insert_with(|| Kept::read(&self.layout));
            let is_kept = |statement: &ImportStatement| {
                let range = self.range_of(statement);
                kept.overlaps(&(range.start..self.layout.line_end(range.end)))
            };
            let parts: Vec<_> = block
                .split(is_kept)
                .filter(|part| !part.is_empty())
                .collect();
            for part in parts {
                if !self.is_sorted(part) && !self.is_order_silenced(part) {
                    self.report_order(part);
                }
            }
        }
        *self.imports = imports;
    }

    fn report_order(&mut self, block: &[ImportStatement]) {
        let (first, last) = (block[0], block[block.len() - 1]);
        let stands_alone = self.tokens[first.first].starts_line()
            && self
                .tokens
                .get(last.next)
                .is_none_or(crate::token::Token::starts_line);
        let offset = self.tokens[first.first].start();
        let mut finding = Finding::new(Rule::UnsortedImports, offset, UNSORTED);
        if !stands_alone {
            SHARED_LINE.clone_into(&mut finding.message);
        } else {
            match self.sorted_block(block) {
                Ok(edit) => finding.fix = Fix::new(vec![edit]),
                Err(message) => finding.message = message,
            }
        }
        self.findings.push(finding);
    }

    /// Whether a comment turns off Ruff's rule for sorted imports.
    fn is_order_silenced(&self, block: &[ImportStatement]) -> bool {
        let start = self.range_of(&block[0]).start;
        let mut comments = self.layout.comments(start..self.layout.line_end(start));
        let is_silenced = comments.any(|span| {
            let comment = self.layout.slice(span.start..span.end);
            comment.split_once("noqa").is_some_and(|(_, codes)| {
                !codes.trim_start().starts_with(':') || codes.contains("I001")
            })
        });
        is_silenced || self.is_file_suppressed("I001")
    }

    fn is_star(&self, statement: &ImportStatement) -> bool {
        self.code(statement.end - 1).is(b'*')
            || (self.code(statement.end - 1).is(b')') && self.code(statement.end - 2).is(b'*'))
    }

    fn is_sorted(&mut self, block: &[ImportStatement]) -> bool {
        let needs_sections = block.len() > 1;
        let mut previous: Option<Key> = None;
        let mut last_plain: Option<Key> = None;
        for (index, statement) in block.iter().enumerate() {
            let Some(key) = self.key(statement, needs_sections) else {
                return false;
            };
            if let Some(previous) = previous
                && (previous >= key && !(previous == key && key.first_name.is_some())
                    || !self.is_spaced(
                        &block[index - 1],
                        statement,
                        previous.section != key.section,
                    ))
            {
                return false;
            }
            if !self.has_statement_comment(statement) && key.first_name.is_some() {
                if last_plain.is_some_and(|plain| plain.shares_module(&key))
                    || previous == Some(key)
                {
                    return false;
                }
                if key.first_name.is_some_and(|name| name.alias.is_none()) {
                    last_plain = Some(key);
                }
            }
            previous = Some(key);
        }
        true
    }

    /// Reads what a statement is sorted by, or `None` if the statement itself is not in order.
    fn key(&mut self, statement: &ImportStatement, needs_section: bool) -> Option<Key<'a>> {
        if self.code(statement.first) != word::FROM {
            let from = statement.first + 1;
            let is_single = !(from..statement.end).any(|at| self.code(at).is(b','));
            let name = self.imported_name(from, statement.end)?;
            return is_single.then(|| Key {
                section: self.section(0, name.name, needs_section),
                level: 0,
                module: name.name,
                alias: name.alias,
                first_name: None,
            });
        }
        let (level, module) = self.module(statement);
        let mut at = self.names_start(statement.first, statement.end);
        at += usize::from(self.code(at).is(b'('));
        let mut first_name: Option<Name> = None;
        let mut previous: Option<Name> = None;
        while at < statement.end && !self.code(at).is(b')') {
            let end = (at..statement.end)
                .find(|&end| self.code(end).is_any(b",)"))
                .unwrap_or(statement.end);
            let name = self.imported_name(at, end)?;
            let has_alias =
                name.alias.is_some() || first_name.is_some_and(|first| first.alias.is_some());
            if previous.is_some_and(|previous| has_alias || previous >= name) {
                return None;
            }
            first_name.get_or_insert(name);
            previous = Some(name);
            at = end + usize::from(self.code(end).is(b','));
        }
        Some(Key {
            section: self.section(level, module, needs_section),
            level,
            module,
            alias: None,
            first_name: Some(first_name?),
        })
    }

    /// Reads `a.b as c` from the tokens between two others.
    pub(super) fn imported_name(&self, from: usize, end: usize) -> Option<Name<'a>> {
        let last = end.checked_sub(1).filter(|&last| last >= from)?;
        let slice = |from: usize, to: usize| {
            self.layout
                .slice(self.tokens[from].start()..self.tokens[to].end())
        };
        Some(if last > from + 1 && self.code(last - 1) == word::AS {
            Name {
                name: slice(from, last - 2),
                alias: Some(slice(last, last)),
            }
        } else {
            Name {
                name: slice(from, last),
                alias: None,
            }
        })
    }

    /// Reads how many dots come before the module of a `from` statement, and its name.
    pub(super) fn module(&self, statement: &ImportStatement) -> (usize, &'a str) {
        let first = statement.first + 1;
        let import = self.names_start(first, statement.end) - 1;
        let start = (first..import)
            .find(|&at| !self.code(at).is(b'.'))
            .unwrap_or(import);
        let module = if start < import {
            self.layout
                .slice(self.tokens[start].start()..self.tokens[import - 1].end())
        } else {
            ""
        };
        (start - first, module)
    }

    /// Finds the group a module belongs to. Without `is_needed`, every module gets the same one.
    pub(super) fn section(&mut self, level: usize, module: &str, is_needed: bool) -> Section {
        let base = module.split('.').next().unwrap_or_default();
        if !is_needed {
            Section::ThirdParty
        } else if level > 0 {
            Section::Local
        } else if base == "__future__" {
            Section::Future
        } else if stdlib::is_standard(base) {
            Section::Standard
        } else if module == "__main__" || self.project.owns_module(self.path, module) {
            Section::FirstParty
        } else {
            Section::ThirdParty
        }
    }

    /// Whether a comment belongs to a whole `from` statement instead of to one of its names.
    fn has_statement_comment(&self, statement: &ImportStatement) -> bool {
        if self.code(statement.first) != word::FROM {
            return false;
        }
        let text = self.layout;
        let range = self.range_of(statement);
        let end = text.line_end(range.end);
        if !text.has_comment(range.start..end) {
            return false;
        }
        let members = self.members(statement);
        let first_line = text.line_end(range.start);
        let is_list = members.len() > 1
            || members
                .first()
                .is_some_and(|member| self.member_range(member).start > first_line);
        let closes_later = members
            .last()
            .is_some_and(|member| text.line_end(self.member_range(member).end) < range.end);
        (is_list && text.has_comment(range.start..first_line))
            || (closes_later && text.has_comment(range.end..end))
    }

    /// Whether a blank line comes before a new group or a comment, and nowhere else.
    fn is_spaced(&self, previous: &ImportStatement, next: &ImportStatement, is_new: bool) -> bool {
        let text = self.layout;
        if !self.tokens[next.first].starts_line() {
            return false;
        }
        let start = text.line_end(self.range_of(previous).end);
        let end = self.tokens[next.first].start();
        let first_comment = text.comments(start..end).next().map(|span| span.start);
        let gap = start..first_comment.unwrap_or(end);
        let newlines = memchr::memchr_iter(b'\n', &self.source[gap]).count();
        newlines == 1 + usize::from(is_new || first_comment.is_some())
            && first_comment.is_none_or(|comment| !text.has_blank_line(comment..end))
    }
}
