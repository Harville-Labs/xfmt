use std::{collections::HashSet, ops::Range};

use xfmt_format::swift::{Id, Kind, Node};

use super::Check;
use crate::{
    Finding, Rule,
    fix::{Edit, Fix},
};

const UNSORTED: &str = "The imports are out of order. Run `xfmt` to sort them.";
const KINDS: &[&str] = &[
    "class",
    "enum",
    "func",
    "let",
    "protocol",
    "struct",
    "typealias",
    "var",
];

/// An import with the comments above it and behind it.
struct Import<'a> {
    group: u8,
    path: &'a str,
    /// The import without comments.
    text: &'a str,
    /// Where its lines are, comments included.
    lines: Range<usize>,
    has_comment: bool,
}

impl<'a> Check<'a> {
    /// Sorts the imports at the start of a file in the groups that swift-format makes.
    pub(super) fn check_imports(&mut self, file: Id) {
        let Some(imports) = self.first_imports(file) else {
            return;
        };
        let (Some(first), Some(last)) = (imports.first(), imports.last()) else {
            return;
        };
        let whole = first.lines.start..last.lines.end;
        let mut seen = HashSet::new();
        let mut sorted: Vec<&Import> = imports
            .iter()
            .filter(|import| seen.insert(import.text) || import.has_comment)
            .collect();
        sorted.sort_by_key(|import| (import.group, import.path));
        let mut text = String::with_capacity(whole.len());
        for (index, import) in sorted.iter().enumerate() {
            if index > 0 {
                let is_new_group = sorted[index - 1].group != import.group;
                text.push_str(if is_new_group { "\n\n" } else { "\n" });
            }
            text.push_str(&self.source[import.lines.clone()]);
        }
        if is_same_order(&imports, &sorted) {
            return;
        }
        let mut finding = Finding::new(Rule::UnsortedImports, first.lines.start, UNSORTED);
        let moves_away = sorted[0].lines != first.lines;
        if !(moves_away && self.has_comment_above(whole.start)) {
            finding.fix = Fix::new(vec![Edit::replace(whole.start, whole.end, text)]);
        }
        self.findings.push(finding);
    }

    /// Whether the line right above holds a comment, which may be about the first import only.
    fn has_comment_above(&self, start: usize) -> bool {
        let line = self.text.line_start(start);
        line > 0 && {
            let above = self.text.line_start(line - 1);
            self.source[above..line].trim_end().ends_with("*/")
                || self.text.has_comment(above..line)
        }
    }

    /// The imports in front of all other code, if each has its own lines.
    fn first_imports(&self, file: Id) -> Option<Vec<Import<'a>>> {
        let list = self.tree.child(file, Node::CodeBlockItemList)?;
        let mut imports: Vec<Import> = Vec::new();
        for item in self.tree.nodes(list) {
            let Some(import) = self.tree.child(item, Node::ImportDecl) else {
                break;
            };
            let tokens = self.tokens(item);
            let is_alone = self.tree.token_kind(tokens.end - 1) != Some(Kind::Semicolon)
                && (imports.is_empty() || self.tree.tokens[tokens.start as usize].starts_line);
            is_alone.then_some(())?;
            let start = self.start(tokens.start);
            let end = self.end(tokens.end - 1);
            let above = match imports.last() {
                Some(last) => self.comments_above(last.lines.end, start)?,
                None => start,
            };
            let line_end = self.text.line_end(end);
            let has_comment = above < start || self.text.has_comment(end..line_end);
            imports.push(Import {
                group: self.group_of(import),
                path: self.path_of(import),
                text: self.source_of(import),
                lines: above..if has_comment { line_end } else { end },
                has_comment,
            });
        }
        Some(imports)
    }

    /// Where the comments start that belong to the import below them. There is no answer if a
    /// comment stands on its own.
    fn comments_above(&self, from: usize, to: usize) -> Option<usize> {
        let first = self.text.comments(from..to).next();
        let Some(first) = first else {
            return Some(to);
        };
        let gap = &self.source[first.start..to];
        let is_attached = !gap.contains("\n\n") && !gap.contains("\n\r\n");
        let is_directive = gap.contains("swift-format-ignore");
        (is_attached && !is_directive).then_some(first.start)
    }

    fn group_of(&self, import: Id) -> u8 {
        let has_attribute = |name: &str| {
            let attributes = self.tree.child(import, Node::AttributeList);
            attributes.is_some_and(|list| {
                let mut attributes = self.tree.nodes(list);
                attributes.any(|attribute| self.word(self.tree.first(attribute) + 1) == name)
            })
        };
        if has_attribute("testable") {
            3
        } else if has_attribute("_implementationOnly") {
            2
        } else {
            u8::from(self.tree.direct_tokens(import).any(|token| {
                self.tree.token_kind(token) == Some(Kind::Keyword)
                    && KINDS.contains(&self.word(token))
            }))
        }
    }

    fn path_of(&self, import: Id) -> &'a str {
        let last = self.tree.last(import);
        let mut first = last;
        while first > self.tree.first(import)
            && self.tree.token_kind(first - 1) == Some(Kind::Period)
        {
            first = first.saturating_sub(2);
        }
        &self.source[self.start(first)..self.end(last)]
    }
}

fn is_same_order(imports: &[Import], sorted: &[&Import]) -> bool {
    imports.len() == sorted.len()
        && imports
            .iter()
            .zip(sorted)
            .all(|(before, after)| before.lines == after.lines)
}
