use crate::{
    Rule,
    code::word,
    fix::{Edit, Fix},
};

use super::{Analysis, imports::Import};

/// Names that a JSX compiler may call without a word in the source.
pub(super) const FACTORIES: &[&str] = &[
    "h",
    "jsx",
    "jsxs",
    "Fragment",
    "React",
    "createElement",
    "preact",
];

impl Analysis<'_> {
    /// Attaches the edits that delete unused imports, given by their tokens, to the first finding
    /// about one.
    pub(super) fn fix_unused_imports(&mut self, first_finding: usize, unused: &[usize]) {
        let has_jsx = self.input.syntax.grammar.has_jsx();
        let is_unused = |token: usize| {
            unused.binary_search(&token).is_ok()
                && !(has_jsx && FACTORIES.contains(&self.text(token)))
        };
        let mut edits = Vec::new();
        let mut whole = Vec::new();
        for import in self.imports.iter() {
            let range = self.import_range(import);
            if self.input.layout.is_suppressed(range) {
                continue;
            }
            let specifiers = self.specifiers(import);
            let is_deleted: Vec<bool> = specifiers
                .iter()
                .map(|specifier| is_unused(specifier.last))
                .collect();
            let keeps_default = import.default.is_some_and(|name| !is_unused(name));
            let keeps_namespace = import.namespace.is_some_and(|name| !is_unused(name));
            let keeps_named = is_deleted.contains(&false);
            if keeps_default || keeps_namespace || keeps_named {
                let keeps_rest = keeps_named || keeps_namespace;
                self.delete_names(import, keeps_default, keeps_rest, &is_deleted, &mut edits);
            } else if !(import.is_bare() || specifiers.is_empty() && import.braces.is_some()) {
                whole.push(*import);
            }
        }
        if !whole.is_empty() && self.stays_a_module(&whole) {
            let drops_values = whole.iter().any(|import| !import.is_type)
                && self.input.surroundings.is_none()
                && self.compilers.drop_unused_imports(self.input.path);
            for import in whole {
                if import.is_type || drops_values {
                    edits.extend(self.delete_import(&import));
                }
            }
        }
        let reported = self.findings[first_finding..]
            .iter_mut()
            .find(|finding| finding.rule == Rule::UnusedImport);
        if let Some(finding) = reported {
            finding.fix = Fix::new(edits);
        }
    }

    fn delete_names(
        &self,
        import: &Import,
        keeps_default: bool,
        keeps_rest: bool,
        is_deleted: &[bool],
        edits: &mut Vec<Edit>,
    ) {
        let layout = &self.input.layout;
        let start = |index: usize| self.tokens[index].start();
        let end = |index: usize| self.tokens[index].end();
        let rest = import.default.map_or(import.first, |name| name + 2);
        let from = import.source - 1;
        let mut delete = |range: std::ops::Range<usize>| {
            if !layout.has_comment(range.clone()) {
                edits.push(Edit::delete(range.start, range.end));
            }
        };
        match import.default {
            Some(name) if !keeps_default => delete(start(name)..start(rest)),
            Some(name) if !keeps_rest => {
                if rest < from {
                    delete(end(name)..end(from - 1));
                }
                return;
            }
            _ => {}
        }
        if let Some((open, close)) = import.braces {
            let members: Vec<_> = self
                .specifiers(import)
                .into_iter()
                .map(|specifier| self.specifier_range(specifier))
                .collect();
            layout.delete_members(&(end(open)..start(close)), &members, is_deleted, edits);
        }
    }

    /// Whether the file still has an import or an export without some imports. Without one, it
    /// would turn from a module into a script.
    fn stays_a_module(&self, deleted: &[Import]) -> bool {
        self.input.surroundings.is_some()
            || deleted.len() < self.imports.len()
            || (0..self.tokens.len())
                .any(|index| self.code(index) == word::EXPORT && self.starts_line(index))
    }

    fn delete_import(&self, import: &Import) -> Option<Edit> {
        let layout = &self.input.layout;
        let range = self.import_range(import);
        let is_safe = self.has_own_lines(import)
            && !layout.has_comment(range.start..layout.line_end(range.end))
            && !self.code(import.end).is_any(b"([`+-/*.,")
            && !self.code(import.end).is_string();
        is_safe.then(|| Edit::delete(layout.line_start(range.start), layout.next_line(range.end)))
    }
}
