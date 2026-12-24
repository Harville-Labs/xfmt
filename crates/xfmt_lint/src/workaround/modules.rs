use std::collections::HashSet;

use crate::{
    Rule,
    code::{Code, word},
    project::Project,
};

use super::Reader;

const WARNINGS: &str = "This hides every warning, also those about your own code. Fix the cause, or name the `category` and the `module` that you can't change.";
const IMPORT_PATH: &str = "A package shouldn't change where Python looks for modules. Import by the full name of the package, and declare what it needs in `pyproject.toml`.";
const PATCHED: &str = "This changes the module for everything else that uses it. Call your own function instead, or pass it to the code that needs it.";
const FARTHEST_HEADER: usize = 4096;
const CHANGES: &[&[u8]] = &[b"insert", b"append", b"extend"];

/// A line that gives a module another function.
struct Patch {
    at: usize,
    /// The name of the function, if it isn't a `lambda`.
    function: Option<Code>,
}

impl Reader<'_> {
    /// Checks `warnings.filterwarnings("ignore")` that names no warning.
    pub(super) fn check_warnings(&mut self) {
        for index in 0..self.tokens.len() {
            let hides = self.code(index).is_word()
                && matches!(self.text(index), b"filterwarnings" | b"simplefilter")
                && index > 1
                && self.reads(index - 2, &["warnings", "."])
                && self.reads(index + 1, &["(", ""])
                && self.quoted(index + 2) == b"ignore"
                && self.close_of(index + 1)
                    == Some(index + 3 + usize::from(self.code(index + 3).is(b',')));
            if hides && !self.is_undone(index - 2) {
                self.report(Rule::Suppression, index - 2, WARNINGS);
            }
        }
    }

    /// Whether the line is in a `with warnings.catch_warnings():`, which ends it.
    fn is_undone(&self, line: usize) -> bool {
        let mut indent = self.tokens[line].indent(self.source);
        for index in (line.saturating_sub(FARTHEST_HEADER)..line).rev() {
            if indent == 0 {
                return false;
            }
            if !self.starts_line(index) {
                continue;
            }
            let outer = self.tokens[index].indent(self.source);
            if outer >= indent {
                continue;
            }
            indent = outer;
            let header = index..self.line_end(index);
            if self.code(index) == word::WITH
                && header
                    .into_iter()
                    .any(|at| self.text(at) == b"catch_warnings")
            {
                return true;
            }
        }
        false
    }

    /// Whether a line is `sys.path.insert(...)` or the like, for a folder of the project.
    fn changes_import_path(&self, line: usize) -> bool {
        self.reads(line, &["sys", ".", "path", "."])
            && CHANGES.contains(&self.text(line + 4))
            && self.names_own_folder(line + 5)
    }

    /// Whether a call names a folder of the project, and not one that a user or a tool asked for.
    fn names_own_folder(&self, open: usize) -> bool {
        let Some(close) = self.close_of(open).filter(|_| self.code(open).is(b'(')) else {
            return false;
        };
        let is_text = self.code(close - 1) == Code::STRING && self.code(close - 2).is_any(b",(");
        is_text
            || (open + 1..close).any(|index| {
                self.code(index).is_word()
                    && !self.is_member(index)
                    && self.comes_from_this_file(index)
            })
    }

    /// Whether this is `__file__`, or a name that a line above makes from it.
    fn comes_from_this_file(&self, index: usize) -> bool {
        if self.text(index) == b"__file__" {
            return true;
        }
        let name = self.code(index);
        let assigned = (index.saturating_sub(FARTHEST_HEADER)..index)
            .rev()
            .find(|&at| {
                self.code(at) == name && self.starts_line(at) && self.code(at + 1).is(b'=')
            });
        assigned.is_some_and(|at| (at..self.line_end(at)).any(|at| self.text(at) == b"__file__"))
    }

    /// Checks for lines such as `json.dumps = ...`, which give a module another function.
    /// Also checks `sys.path.insert(...)` in a package.
    pub(super) fn check_module_lines(&mut self, project: &mut Project) {
        let mut patches = Vec::new();
        let starts = self.tokens.windows(2).enumerate();
        let lines = starts.filter(|(_, pair)| pair[1].code().is(b'.') && pair[0].starts_line());
        for (line, _) in lines {
            if self.changes_import_path(line) && project.has_package(self.path) {
                self.report(Rule::ImportPath, line, IMPORT_PATH);
            }
            patches.extend(self.patch(line));
        }
        if patches.is_empty() {
            return;
        }
        let modules = self.modules();
        let functions = self.functions();
        for Patch { at, function } in patches {
            let is_own = function.is_none_or(|function| functions.contains(&function));
            if is_own && modules.contains(&self.code(at)) {
                self.report(Rule::PatchedModule, at, PATCHED);
            }
        }
    }

    fn patch(&self, at: usize) -> Option<Patch> {
        if !self.code(at).is_python_name() {
            return None;
        }
        let mut end = at + 1;
        while self.code(end).is(b'.') && self.code(end + 1).is_word() {
            end += 2;
        }
        if !self.code(end).is(b'=') || is_made_to_replace(self.text(end - 1)) {
            return None;
        }
        let value = self.code(end + 1);
        if value == word::LAMBDA {
            return Some(Patch { at, function: None });
        }
        let is_name = value.is_python_name() && self.starts_line(end + 2);
        is_name.then_some(Patch {
            at,
            function: Some(value),
        })
    }

    /// The names that `import a` and `import a.b as c` give to modules.
    fn modules(&self) -> HashSet<Code> {
        let mut names = HashSet::new();
        for index in 0..self.tokens.len() {
            if self.code(index) != word::IMPORT || !self.starts_line(index) {
                continue;
            }
            let end = self.line_end(index);
            let mut first = index + 1;
            for at in index + 1..=end {
                if at == end || self.code(at).is(b',') {
                    let is_renamed = self.code(at - 2) == word::AS;
                    names.insert(self.code(if is_renamed { at - 1 } else { first }));
                    first = at + 1;
                }
            }
        }
        names
    }

    fn functions(&self) -> HashSet<Code> {
        let indexes = 1..self.tokens.len();
        indexes
            .filter(|&index| matches!(self.code(index - 1), word::DEF | word::CLASS))
            .filter(|&index| !matches!(self.text(index + 2), b"self" | b"cls"))
            .map(|index| self.code(index))
            .collect()
    }
}

/// Whether the documentation of a module says to assign to this name.
fn is_made_to_replace(name: &[u8]) -> bool {
    name.ends_with(b"hook") || matches!(name, b"showwarning" | b"formatwarning")
}
