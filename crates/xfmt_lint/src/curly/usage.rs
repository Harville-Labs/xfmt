use crate::{
    Rule,
    code::{Code, word},
    component::Mentions,
    fix::Edit,
};

use super::{Analysis, locals::Locals};

const USED: u8 = 1;
const ASSIGNED: u8 = 2;
const IN_TEXT: u8 = 4;
/// Svelte's own style declares what these return with `let`.
const RUNES: &[&str] = &["$derived", "$props"];
const LONGEST_PATTERN: usize = 64;
const LONGEST_DECLARATION: usize = 256;

#[derive(Default)]
pub(super) struct Usage {
    marks: Vec<u8>,
    imports: Vec<usize>,
    declarations: Vec<usize>,
    mentions: Mentions,
    pub(super) locals: Locals,
}

impl Usage {
    fn clear(&mut self, codes: usize) {
        self.marks.clear();
        self.marks.resize(codes, 0);
        self.imports.clear();
        self.declarations.clear();
        self.mentions.clear();
        self.locals.clear(codes);
    }

    /// Whether the file runs text that may read any name.
    pub(super) fn is_read_by_text(&self) -> bool {
        self.has(word::EVAL, USED)
    }

    fn mark(&mut self, code: Code, mark: u8) {
        if let Some(marks) = self.marks.get_mut(code.0 as usize) {
            *marks |= mark;
        }
    }

    fn has(&self, code: Code, mark: u8) -> bool {
        let marks = self.marks.get(code.0 as usize).copied();
        marks.unwrap_or(u8::MAX) & mark != 0
    }
}

/// Walks along the top level of a file, to tell which tokens lie on it. Asked in order.
#[derive(Default)]
struct TopLevel {
    at: usize,
}

impl TopLevel {
    fn contains(&mut self, analysis: &Analysis, index: usize) -> bool {
        while self.at < index {
            self.at = analysis.close_of(self.at).unwrap_or(self.at) + 1;
        }
        self.at == index
    }
}

impl Analysis<'_> {
    pub(super) fn check_names(&mut self) {
        self.usage.clear(self.interner.code_count());
        let mut at = 0;
        while at < self.tokens.len() {
            let code = self.code(at);
            if code == word::IMPORT && self.starts_import(at) {
                at = self.import(at + 1);
                continue;
            }
            if code.is_word() {
                let is_spread = at > 1 && self.code(at - 2).is(b'.');
                if self.previous(at).is(b'.') && !is_spread {
                    at += 1;
                    continue;
                }
                self.note_word(at, code);
                if matches!(code, word::OF | word::IN) && self.previous(at).is_any(b"]}") {
                    self.note_pattern(at - 1);
                }
            } else if code.is(b'=') && self.previous(at).is_any(b"])}") {
                self.note_pattern(at - 1);
            }
            self.track_local(at, code);
            at += 1;
        }
        let is_candidate = |&index: &usize| !self.usage.has(self.code(index), USED);
        let has_unused = self.usage.imports.iter().any(is_candidate);
        self.find_unused_locals();
        let has_declarations = !self.usage.declarations.is_empty() || !self.usage.locals.is_empty();
        if has_unused || has_declarations {
            self.note_text();
            self.note_surroundings();
        }
        let is_module = has_declarations && self.is_module();
        self.report_imports();
        self.report_declarations(is_module);
        self.report_unused_locals(is_module);
    }

    fn starts_import(&self, index: usize) -> bool {
        self.tokens[index].starts_line()
            && !self.previous(index).is(b'.')
            && !self.code(index + 1).is_any(b"(.:")
    }

    fn import(&mut self, from: usize) -> usize {
        let mut at = from;
        if self.code(at) == word::TYPE
            && !matches!(self.code(at + 1), word::FROM)
            && !self.code(at + 1).is_any(b",=")
        {
            at += 1;
        }
        while at < self.tokens.len() {
            let code = self.code(at);
            if code.is_string() {
                return at + 1;
            }
            if code.is_any(b"=;") {
                return at;
            }
            if code == word::FROM && self.code(at + 1).is_string() {
                return at + 2;
            }
            let is_binding = code.is_word()
                && self.code(at + 1) != word::AS
                && !(code == word::TYPE && self.code(at + 1).is_word())
                && !(code == word::AS && !self.previous(at).is_any(b"{,"));
            if is_binding {
                self.usage.imports.push(at);
            }
            at += 1;
        }
        at
    }

    fn note_word(&mut self, index: usize, code: Code) {
        self.usage.mark(code, USED);
        let previous = self.previous(index);
        if previous == word::LET {
            self.note_declaration(index);
            return;
        }
        let next = self.code(index + 1);
        let after = self.code(index + 2);
        let is_repeated = next == after && next.is_any(b"+-?<>*");
        let is_logical = next.is_any(b"|&>") && matches!(after, Code::UPDATE | Code::AT_LEAST);
        let is_prefixed = previous.is_any(b"+-") && index > 1 && self.code(index - 2) == previous;
        let is_loop = previous.is(b'(') && matches!(next, word::OF | word::IN);
        let is_direct = next.is_any(b"=!") || next == Code::UPDATE;
        if is_direct || is_repeated || is_logical || is_prefixed || is_loop {
            self.usage.mark(code, ASSIGNED);
        }
    }

    fn note_pattern(&mut self, close: usize) {
        let open = self.partner(close).unwrap_or(close);
        if close - open > LONGEST_PATTERN || open == close {
            self.usage.declarations.clear();
            return;
        }
        for index in open..close {
            self.usage.mark(self.tokens[index].code(), ASSIGNED);
        }
    }

    fn note_declaration(&mut self, name: usize) {
        let is_exported = name > 1 && matches!(self.code(name - 2), word::EXPORT | word::DECLARE);
        let is_loop = name > 1 && self.code(name - 2).is(b'(');
        if is_exported || is_loop || !self.code(name + 1).is_any(b"=:") {
            return;
        }
        let mut has_value = false;
        let mut at = name + 1;
        while at < name + LONGEST_DECLARATION {
            let code = self.code(at);
            let ends_line = self
                .tokens
                .get(at)
                .is_none_or(|token| token.starts_line() && token.code().is_word());
            if code.is(b';') || ends_line {
                break;
            }
            if code.is(b',') {
                return;
            }
            if code.is(b'=') {
                if self.input.surroundings.is_some() && RUNES.contains(&self.text(at + 1)) {
                    return;
                }
                has_value = true;
            }
            at = if code.is_any(b"([{") {
                let Some(close) = self.close_of(at) else {
                    return;
                };
                close + 1
            } else {
                at + 1
            };
        }
        if has_value {
            self.usage.declarations.push(name);
        }
    }

    fn note_text(&mut self) {
        let is_word = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$');
        let mut found = Vec::new();
        let strings = self
            .tokens
            .iter()
            .filter(|token| token.code().is_string())
            .map(|token| token.text(self.input.source))
            .filter(|text| memchr::memchr(b'{', text).is_some());
        for text in strings.chain(self.input.doc_comments()) {
            for word in text.split(|byte| !is_word(byte)) {
                if !word.is_empty() {
                    found.push(self.interner.intern(word));
                }
            }
        }
        for code in found {
            self.usage.mark(code, IN_TEXT);
        }
    }

    /// Notes the names that the rest of a component uses, or that its framework reads from here.
    fn note_surroundings(&mut self) {
        let Some(surroundings) = self.input.surroundings else {
            return;
        };
        self.usage.mentions.read(surroundings);
        let mut is_export = false;
        for index in 0..self.tokens.len() {
            let code = self.code(index);
            if code.is(b'{') {
                is_export = self.previous(index) == word::EXPORT;
            } else if code.is(b'}') {
                is_export = false;
            } else if code.is_word() && (is_export || self.text(index).starts_with('$')) {
                let name = self.tokens[index].text(self.input.source);
                self.usage.mentions.add(name);
            }
        }
    }

    fn is_mentioned(&self, index: usize) -> bool {
        let name = self.tokens[index].text(self.input.source);
        self.input.surroundings.is_some() && self.usage.mentions.contains(name)
    }

    /// Whether a name appears where only the text of the file shows it.
    pub(super) fn is_named_elsewhere(&self, index: usize) -> bool {
        self.usage.has(self.code(index), IN_TEXT) || self.is_mentioned(index)
    }

    fn report_imports(&mut self) {
        let is_script = self
            .input
            .path
            .extension()
            .is_some_and(|extension| ["tsx", "jsx", "js"].iter().any(|jsx| extension == *jsx));
        let is_jsx_factory = |name: &str| {
            self.input.surroundings.is_some()
                && self.input.syntax.grammar.has_jsx()
                && matches!(name, "h" | "React")
        };
        let first_finding = self.findings.len();
        let mut unused = Vec::new();
        for position in 0..self.usage.imports.len() {
            let index = self.usage.imports[position];
            let code = self.code(index);
            if self.usage.has(code, USED | IN_TEXT)
                || (is_script && code == word::REACT)
                || self.is_mentioned(index)
            {
                continue;
            }
            let name = self.text(index);
            if is_jsx_factory(name) {
                continue;
            }
            let message = format!("`{name}` is imported but never used. Delete the import.");
            self.report(Rule::UnusedImport, index, message);
            unused.push(index);
        }
        if !unused.is_empty() {
            self.fix_unused_imports(first_finding, &unused);
        }
    }

    fn report_declarations(&mut self, is_module: bool) {
        let mut top_level = TopLevel::default();
        for position in 0..self.usage.declarations.len() {
            let index = self.usage.declarations[position];
            if self.usage.has(self.code(index), ASSIGNED | IN_TEXT) || self.is_mentioned(index) {
                continue;
            }
            let name = self.text(index);
            let message = format!("`{name}` never changes. Declare it with `const`.");
            let keyword = self.tokens[index - 1];
            let is_safe =
                !self.usage.is_read_by_text() && (is_module || !top_level.contains(self, index));
            let edit = Edit::replace(keyword.start(), keyword.end(), "const");
            let edits = if is_safe { vec![edit] } else { Vec::new() };
            self.report_with(Rule::PreferConst, index - 1, message, edits);
        }
    }

    /// Whether other files can't see the variables at the top of this one.
    fn is_module(&self) -> bool {
        let is_common_module = |index: usize| {
            matches!(self.code(index), word::EXPORT)
                || matches!(self.text(index), "require" | "module" | "exports")
        };
        self.input.surroundings.is_some()
            || !self.imports.is_empty()
            || (0..self.tokens.len()).any(is_common_module)
    }
}
