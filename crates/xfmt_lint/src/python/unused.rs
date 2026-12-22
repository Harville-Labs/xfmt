use std::ops::Range;

use memchr::memmem;

use crate::{
    Rule,
    code::Code,
    fix::{Edit, Fix},
};

use super::{
    Analysis,
    imports::{ImportStatement, Member},
    names::BindingKind,
};

/// The names that may be used in a way that the unused check can't see.
#[derive(Default)]
struct Purposes<'a> {
    /// Imported on another line too, where a comment says that nobody uses them here.
    suppressed: Vec<Code>,
    parameters: Vec<Code>,
    in_text: Vec<&'a [u8]>,
}

impl Analysis<'_> {
    /// Attaches the edits that delete every unused import to the first finding about one.
    pub(super) fn fix_unused_imports(&mut self, first_finding: usize, mut unused: Vec<usize>) {
        let is_shared = self
            .path
            .file_name()
            .is_some_and(|name| name == "conftest.py")
            || self.has_open_exports
            || self.reads_names_by_text;
        if is_shared || self.is_file_suppressed("F401") {
            return;
        }
        unused.sort_unstable();
        let purposes = self.purposes(&unused);
        let mut edits = Vec::new();
        let mut deleted: Vec<ImportStatement> = Vec::new();
        for &statement in self.imports.iter() {
            let from = unused.partition_point(|&token| token < statement.first);
            let has_unused = unused.get(from).is_some_and(|&token| token < statement.end);
            if !has_unused || statement.is_watched {
                continue;
            }
            let members = self.members(&statement);
            let is_deleted: Vec<bool> = members
                .iter()
                .map(|member| {
                    unused.binary_search(&member.name).is_ok()
                        && !self.has_purpose(member, &purposes)
                })
                .collect();
            let range = self.range_of(&statement);
            if is_deleted.contains(&false) {
                let ranges: Vec<_> = members
                    .iter()
                    .map(|member| self.member_range(member))
                    .collect();
                self.layout
                    .delete_members(&range, &ranges, &is_deleted, &mut edits);
            } else if !self.layout.is_explained(range) {
                deleted.push(statement);
            }
        }
        for run in
            deleted.chunk_by(|left, right| left.next == right.first && left.block == right.block)
        {
            self.delete_run(run, &mut edits);
        }
        let reported = self.findings[first_finding..]
            .iter_mut()
            .find(|finding| finding.rule == Rule::UnusedImport);
        if let Some(finding) = reported {
            finding.fix = Fix::new(edits);
        }
    }

    /// Whether a comment turns off one of Ruff's rules for the whole file.
    pub(super) fn is_file_suppressed(&self, rule: &str) -> bool {
        let source = self.source;
        self.layout.spans.iter().any(|span| {
            let text = &source[span.start..span.end];
            text.starts_with(b"#")
                && [&b"ruff: noqa"[..], b"flake8: noqa"].iter().any(|marker| {
                    memmem::find(text, marker).is_some_and(|at| {
                        let codes = text[at + marker.len()..].trim_ascii();
                        codes.is_empty() || memmem::find(codes, rule.as_bytes()).is_some()
                    })
                })
        })
    }

    fn purposes(&self, unused: &[usize]) -> Purposes<'_> {
        let mut suppressed = Vec::new();
        for statement in self.imports.iter() {
            let from = unused.partition_point(|&token| token < statement.first);
            let tokens = unused[from..]
                .iter()
                .take_while(|&&token| token < statement.end);
            let mut names = tokens.map(|&token| self.code(token)).peekable();
            if names.peek().is_some() && self.layout.is_suppressed(self.range_of(statement)) {
                suppressed.extend(names);
            }
        }
        suppressed.sort_unstable();
        let bindings = self.names.bindings.iter();
        let mut parameters: Vec<_> = bindings
            .filter(|binding| binding.kind == BindingKind::Parameter)
            .map(|binding| binding.code)
            .collect();
        parameters.sort_unstable();
        parameters.dedup();
        let mut in_text = Vec::new();
        for marker in [&b">>> "[..], b"... "] {
            let mut end = 0;
            for at in memmem::find_iter(self.source, marker) {
                if at < end || !self.layout.is_blank(self.layout.line_start(at)..at) {
                    continue;
                }
                end = self.layout.line_end(at);
                let words = self.source[at..end].split(|byte| !is_name(*byte));
                in_text.extend(words.filter(|word| !word.is_empty()));
            }
        }
        for span in self.layout.spans {
            let comment = &self.source[span.start..span.end];
            if comment.starts_with(b"# type:") {
                in_text.extend(comment.split(|byte| !is_name(*byte)));
            }
        }
        in_text.sort_unstable();
        in_text.dedup();
        Purposes {
            suppressed,
            parameters,
            in_text,
        }
    }

    /// Whether pytest may pass the import to a test by name, or a doctest or a type comment uses it.
    fn has_purpose(&self, member: &Member, purposes: &Purposes) -> bool {
        let token = self.tokens[member.name];
        let name = token.text(self.source);
        purposes.suppressed.binary_search(&token.code()).is_ok()
            || purposes.parameters.binary_search(&token.code()).is_ok()
            || purposes.in_text.binary_search(&name).is_ok()
    }

    /// Deletes statements that follow each other, and leaves `pass` where they were a whole block.
    fn delete_run(&self, run: &[ImportStatement], edits: &mut Vec<Edit>) {
        let (Some(first), Some(last)) = (run.first(), run.last()) else {
            return;
        };
        let opens_block = first.first == 0 || self.code(first.first - 1).is(b':');
        let has_own_line = self.tokens[first.first].starts_line();
        let next = self.tokens.get(last.next);
        let closes_block = next.is_none_or(|next| {
            let outdents =
                || next.indent(self.source) < self.tokens[first.first].indent(self.source);
            next.starts_line() && (!has_own_line || outdents())
        });
        if opens_block && !closes_block && self.code(last.next).is_string() {
            return;
        }
        for (index, statement) in run.iter().enumerate() {
            let range = self.range_of(statement);
            let needs_body = index == 0 && opens_block && closes_block && first.first > 0;
            edits.push(if needs_body {
                Edit::replace(range.start, range.end, "pass")
            } else {
                let range = self.with_separator(statement, range);
                Edit::delete(range.start, range.end)
            });
        }
    }

    fn with_separator(&self, statement: &ImportStatement, range: Range<usize>) -> Range<usize> {
        let starts_line = |index: usize| {
            self.tokens
                .get(index)
                .is_none_or(crate::token::Token::starts_line)
        };
        let ends_line = starts_line(statement.next);
        if starts_line(statement.first) {
            let line = self.layout.line_start(range.start);
            return if ends_line {
                line..self
                    .layout
                    .next_line(self.end_with_semicolon(statement, range.end))
            } else {
                range.start..self.tokens[statement.next].start()
            };
        }
        if ends_line {
            self.tokens[statement.first - 1].start()..range.end
        } else {
            range.start..self.tokens[statement.next].start()
        }
    }

    fn end_with_semicolon(&self, statement: &ImportStatement, end: usize) -> usize {
        if self.code(statement.end).is(b';') && statement.next > statement.end {
            self.tokens[statement.end].end()
        } else {
            end
        }
    }
}

fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}
