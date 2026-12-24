use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Analysis, blocks::BlockKind, names::BindingKind, outline::Outline};

const STAR: &str =
    "Import the names you use. `import *` hides where names come from and breaks unused checks.";

/// An import statement, by the tokens it spans.
#[derive(Debug, Clone, Copy)]
pub(super) struct ImportStatement {
    pub(super) first: usize,
    pub(super) end: usize,
    /// The first token of the next statement.
    pub(super) next: usize,
    pub(super) block: u32,
    /// Whether it is right inside a `try` or a `with`, which may watch what importing does.
    pub(super) is_watched: bool,
}

/// One of the things that a statement imports, by its first and last token.
#[derive(Debug, Clone, Copy)]
pub(super) struct Member {
    pub(super) first: usize,
    pub(super) last: usize,
    /// The token of the name it gets.
    pub(super) name: usize,
}

impl Analysis<'_> {
    pub(super) fn import_statement(&mut self, at: usize, outline: &Outline) {
        self.imports.push(ImportStatement {
            first: at,
            end: outline.end,
            next: outline.next,
            block: self.block_id(),
            is_watched: matches!(self.block().kind, BlockKind::Try | BlockKind::With),
        });
        if self.code(at) == word::IMPORT {
            self.import(at + 1, outline.end);
        } else {
            self.import_from(at + 1, outline.end);
        }
    }

    fn import(&mut self, from: usize, end: usize) {
        let mut at = from;
        while at < end {
            let first = at;
            while at < end && !self.code(at).is(b',') && self.code(at) != word::AS {
                at += 1;
            }
            if self.code(at) == word::AS && at < end {
                let root = self.code(first);
                let offset = self.tokens[first].start();
                self.names.may_use(root, offset);
                self.bind_alias(at - 1, at + 1, at == first + 1);
                if at == first + 1 && self.text(first) == "typing" {
                    self.unions.typing_alias = Some(self.code(at + 1));
                }
                at += 2;
            } else {
                let kind = if at == first + 1 {
                    BindingKind::Import
                } else {
                    BindingKind::Submodule
                };
                self.names
                    .bind(self.code(first), first, kind, self.block_id());
            }
            at += 1;
        }
    }

    fn import_from(&mut self, from: usize, end: usize) {
        let is_future = self.code(from) == word::FUTURE;
        let mut at = self.names_start(from, end);
        self.note_known_names(from, at, end);
        while at < end {
            let code = self.code(at);
            if code.is(b'*') {
                self.has_star_import = true;
                self.report(Rule::StarImport, at, STAR);
            } else if self.code(at + 1) == word::AS && !is_future {
                self.bind_alias(at, at + 2, true);
                at += 2;
            } else if code.is_python_name() {
                let kind = if is_future {
                    BindingKind::Other
                } else {
                    BindingKind::Import
                };
                self.names.bind(code, at, kind, self.block_id());
            }
            at += 1;
        }
    }

    /// Notes names of the standard library that rules look for.
    fn note_known_names(&mut self, module: usize, names: usize, end: usize) {
        let codes: Vec<_> = (names..end).map(|at| self.code(at)).collect();
        let imports = |name: Code| codes.contains(&name);
        match self.text(module) {
            "typing" | "typing_extensions" => {
                self.unions.imports_optional |= imports(word::OPTIONAL);
                self.unions.imports_union |= imports(word::UNION);
            }
            "__future__" => {
                self.unions.are_annotations_lazy |=
                    (names..end).any(|at| self.text(at) == "annotations");
            }
            "functools" => self.imports_functools = true,
            "subprocess" => {
                let processes = [word::RUN, word::CALL];
                let imported = processes.into_iter().filter(|&name| imports(name));
                self.imported_processes.extend(imported);
            }
            _ => {}
        }
    }

    /// The token after the `import` of a `from` statement.
    pub(super) fn names_start(&self, from: usize, end: usize) -> usize {
        let import = (from..end).find(|&at| self.code(at) == word::IMPORT);
        import.unwrap_or(end) + 1
    }

    fn bind_alias(&mut self, original: usize, alias: usize, is_plain: bool) {
        let code: Code = self.code(alias);
        let kind = if is_plain && self.code(original) == code {
            BindingKind::Reexport
        } else {
            BindingKind::Import
        };
        self.names.bind(code, alias, kind, self.block_id());
    }

    pub(super) fn members(&self, statement: &ImportStatement) -> Vec<Member> {
        let mut at = if self.code(statement.first) == word::FROM {
            self.names_start(statement.first, statement.end)
        } else {
            statement.first + 1
        };
        at += usize::from(self.code(at).is(b'('));
        let mut members = Vec::new();
        while at < statement.end && !self.code(at).is(b')') {
            let first = at;
            while at < statement.end && !self.code(at).is_any(b",)") {
                at += 1;
            }
            if at > first {
                let last = at - 1;
                let is_alias = last > first && self.code(last - 1) == word::AS;
                members.push(Member {
                    first,
                    last,
                    name: if is_alias { last } else { first },
                });
            }
            at += usize::from(self.code(at).is(b','));
        }
        members
    }

    pub(super) fn member_range(&self, member: &Member) -> Range<usize> {
        self.tokens[member.first].start()..self.tokens[member.last].end()
    }

    pub(super) fn range_of(&self, statement: &ImportStatement) -> Range<usize> {
        self.tokens[statement.first].start()..self.tokens[statement.end - 1].end()
    }
}
