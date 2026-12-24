use std::collections::HashMap;

use crate::{
    code::{Code, word},
    interner::stable_hash,
    token::Token,
};

use super::{
    Script, Spots, code_at,
    links::{Kind, LinkKind, Links, Moment},
    names::{Names, short},
};

/// Functions that take a path to a module and don't fail without it.
const MENTIONING: &[&[u8]] = &[
    b"mock",
    b"unmock",
    b"doMock",
    b"importActual",
    b"importMock",
    b"requireActual",
    b"requireMock",
    b"resolve",
    b"URL",
    b"Worker",
    b"SharedWorker",
    b"glob",
    b"globEager",
    b"context",
    b"register",
];

/// Reads what a script imports, exports and defines.
pub(super) struct Reader<'a> {
    script: Script<'a>,
    tokens: &'a [Token],
    names: &'a Names,
    spots: Spots<'a>,
    links: &'a mut Links,
    depth: usize,
    /// The depths at which a `try` opened.
    guarded: Vec<usize>,
    /// The last definition, until the statement after it starts.
    definition: Option<(usize, Kind, bool)>,
    /// Whether the statement is `export const a = 1, b = 2`.
    exports_list: bool,
    /// The names of `import * as a`, with the place of the import in the links.
    namespaces: HashMap<Code, usize>,
}

impl<'a> Reader<'a> {
    pub(super) fn new(
        script: Script<'a>,
        tokens: &'a [Token],
        names: &'a Names,
        links: &'a mut Links,
    ) -> Self {
        Self {
            script,
            tokens,
            names,
            spots: Spots::new(script.source, script.start),
            links,
            depth: 0,
            guarded: Vec::new(),
            definition: None,
            exports_list: false,
            namespaces: HashMap::new(),
        }
    }

    pub(super) fn read(mut self) {
        for index in 0..self.tokens.len() {
            let code = self.code(index);
            if self.depth == 0 && self.starts_statement(index, code) {
                self.finish_definition(index);
                self.exports_list = false;
                self.define(index);
            }
            if code.opens() {
                self.depth += 1;
                if code.is(b'{') && self.before(index) == word::TRY {
                    self.guarded.push(self.depth);
                }
            } else if code.closes() {
                if self.guarded.last() == Some(&self.depth) {
                    self.guarded.pop();
                }
                self.depth = self.depth.saturating_sub(1);
            } else if code == word::IMPORT {
                self.import(index);
            } else if code == word::EXPORT && self.depth == 0 {
                self.export(index);
            } else if code.is_string() {
                self.string(index);
            } else if code.is(b',')
                && self.exports_list
                && self.depth == 0
                && self.code(index + 1).is_word()
            {
                self.offer(index + 1);
            }
        }
        self.finish_definition(self.tokens.len());
        self.links.exports.sort_unstable();
        self.mark_whole_namespaces();
    }

    fn mark_whole_namespaces(&mut self) {
        if self.namespaces.is_empty() {
            return;
        }
        for index in 0..self.tokens.len() {
            let is_whole = !self.code(index + 1).is(b'.')
                && !self.before(index).is(b'.')
                && self.before(index) != word::AS;
            if is_whole && let Some(&link) = self.namespaces.get(&self.code(index)) {
                self.links.links[link].kind = LinkKind::Whole;
            }
        }
    }

    fn code(&self, index: usize) -> Code {
        code_at(self.tokens, index)
    }

    fn before(&self, index: usize) -> Code {
        index
            .checked_sub(1)
            .map_or(Code::NONE, |index| self.code(index))
    }

    fn text(&self, index: usize) -> &'a [u8] {
        let token = self.tokens.get(index);
        token.map_or(b"", |token| token.text(self.script.source))
    }

    fn starts_statement(&self, index: usize, code: Code) -> bool {
        code.is_word() && (self.tokens[index].starts_line() || self.before(index).is_any(b";}"))
    }

    fn hash(&self, index: usize) -> u32 {
        short(stable_hash(self.text(index)))
    }

    fn offer(&mut self, index: usize) {
        self.links.exports.push(self.hash(index));
    }

    fn add(&mut self, index: usize, kind: LinkKind, from: &[u8], moment: Moment) {
        let spot = self.spots.locate(self.tokens[index].start());
        let text = String::from_utf8_lossy(from);
        let is_optional = !self.guarded.is_empty();
        self.links
            .add(spot, kind, text.chars(), is_optional, moment);
    }

    /// The text of a string without placeholders, by its token.
    fn plain(&self, index: usize) -> Option<&'a [u8]> {
        let text = self.text(index);
        let inner = text.get(1..text.len().checked_sub(1)?)?;
        let is_plain = self.code(index).is_string()
            && !(text[0] == b'`' && memchr::memmem::find(inner, b"${").is_some())
            && !inner.contains(&b'\\');
        is_plain.then_some(inner)
    }

    fn string(&mut self, index: usize) {
        let Some(from) = self.plain(index) else {
            return;
        };
        let before = self.before(index);
        if before.is_word() && self.text(index - 1) == b"module" {
            if index > 1 && self.code(index - 2) == word::DECLARE {
                let name = String::from_utf8_lossy(from);
                self.links.declared.push(name.into());
            }
            return;
        }
        if !before.is_any(b"([,") || index < 2 {
            return;
        }
        let function = self.text(index - 2);
        if before.is(b'(') && function == b"require" {
            let is_whole = self.code(index + 1).is(b')');
            if is_whole && !self.code(index.saturating_sub(3)).is(b'.') {
                self.add(index, LinkKind::Module, from, self.moment());
            }
        } else if from.starts_with(b".") || from.starts_with(b"/") || from.contains(&b'/') {
            let is_path = from.len() < 200 && !from.contains(&b' ') && !from.contains(&b'\n');
            if is_path && (MENTIONING.contains(&function) || from.starts_with(b".")) {
                self.add(index, LinkKind::Mention, from, Moment::Later);
            }
        }
    }

    fn import(&mut self, index: usize) {
        let next = self.code(index + 1);
        if self.before(index).is(b'.') || next.is_any(b".:") {
            return;
        }
        if next.is(b'(') {
            if let Some(from) = self.plain(index + 2) {
                if self.code(index + 3).is_any(b"),") {
                    self.add(index + 2, LinkKind::Module, from, Moment::Later);
                }
            } else {
                let text = self.text(index + 2);
                let end = memchr::memmem::find(text, b"${").unwrap_or(0);
                if let Some(start) = text.get(1..end) {
                    let pattern = [start, b"*"].concat();
                    self.add(index + 2, LinkKind::Mention, &pattern, Moment::Later);
                }
            }
            return;
        }
        if self.depth > 0 {
            return;
        }
        let mut at = index + 1;
        let is_type = next == word::TYPE
            && (self.code(at + 1).is_any(b"{*")
                || (self.code(at + 1).is_word()
                    && !(self.code(at + 1) == word::FROM && self.code(at + 2).is_string())));
        at += usize::from(is_type);
        let default = (self.code(at).is_word()).then_some(at);
        if default.is_some() {
            at += 1 + usize::from(self.code(at + 1).is(b','));
        }
        self.names_from(at, default, is_type);
    }

    /// Reads `{ a, b as c } from "d"`, `* as a from "b"` or `from "a"`, which ends an import or
    /// an export. Returns the end of the names in braces.
    fn names_from(
        &mut self,
        start: usize,
        default: Option<usize>,
        is_type: bool,
    ) -> Option<(usize, usize)> {
        let mut at = start;
        let mut braces = None;
        let mut kind = LinkKind::Module;
        let mut namespace = None;
        if self.code(at).is(b'{') {
            let close = (at..self.tokens.len()).find(|&index| self.code(index).is(b'}'))?;
            braces = Some((at + 1, close));
            at = close + 1;
        } else if self.code(at).is(b'*') {
            at += 1;
            if self.code(at) == word::AS {
                namespace = Some(self.code(at + 1)).filter(|name| name.is_word());
                at += 2;
            } else {
                kind = LinkKind::Everything;
            }
        }
        if self.code(at) == word::FROM {
            at += 1;
        } else if at != start || default.is_some() {
            return braces;
        }
        let Some(from) = self.plain(at) else {
            return braces;
        };
        if default.is_some() || braces.is_some() {
            kind = LinkKind::Names;
        }
        let has_only_types = || {
            braces.is_some_and(|(open, close)| {
                let mut starts = (open..close).filter(|&at| self.starts_part(open, at));
                open < close && starts.all(|at| self.skip_type(at, close) > at)
            })
        };
        let moment = if is_type || (default.is_none() && has_only_types()) {
            Moment::Never
        } else {
            Moment::Start
        };
        if let Some(name) = namespace.filter(|_| default.is_none()) {
            self.namespaces.insert(name, self.links.links.len());
        }
        self.add(at, kind, from, moment);
        if let Some(default) = default {
            let spot = self.spots.locate(self.tokens[default].start());
            let name = short(stable_hash(b"default"));
            self.links.want(spot, name, self.text(default));
        }
        if let Some((open, close)) = braces {
            for part in self.parts(open, close) {
                if self.code(part).is_word() {
                    let spot = self.spots.locate(self.tokens[part].start());
                    self.links.want(spot, self.hash(part), self.text(part));
                }
            }
        }
        braces
    }

    /// The first token of each name between braces, after its `type`.
    fn parts(&self, open: usize, close: usize) -> Vec<usize> {
        let starts = (open..close).filter(|&at| self.starts_part(open, at));
        starts.map(|at| self.skip_type(at, close)).collect()
    }

    fn starts_part(&self, open: usize, at: usize) -> bool {
        at == open || self.before(at).is(b',')
    }

    /// The token after the `type` in front of a name, or the same one without it.
    fn skip_type(&self, at: usize, close: usize) -> usize {
        let next = self.code(at + 1);
        let is_modifier = self.code(at) == word::TYPE
            && next.is_word()
            && !(next == word::AS && !self.code(at + 3).is_word());
        at + usize::from(is_modifier && at + 1 < close)
    }

    /// When a call runs whose brackets are open.
    fn moment(&self) -> Moment {
        if self.depth > 1 {
            Moment::Later
        } else {
            Moment::Start
        }
    }

    fn export(&mut self, index: usize) {
        let mut at = index + 1;
        let next = self.code(at);
        if next == word::DEFAULT {
            self.offer(at);
        } else if next.is(b'{') || (next == word::TYPE && self.code(at + 1).is_any(b"{*")) {
            let is_type = next == word::TYPE;
            at += usize::from(is_type);
            if self.code(at).is(b'*') {
                self.export_everything(at, is_type);
            } else if let Some((open, close)) = self.names_from(at, None, is_type) {
                for part in self.parts(open, close) {
                    let is_renamed = self.code(part + 1) == word::AS;
                    self.offer(if is_renamed { part + 2 } else { part });
                }
            }
        } else if next.is(b'*') {
            self.export_everything(at, false);
        } else if next.is(b'=') || next == word::AS || next == word::IMPORT {
            self.links.has_open_exports = true;
        } else {
            self.export_declaration(at);
        }
    }

    fn export_everything(&mut self, star: usize, is_type: bool) {
        if self.code(star + 1) == word::AS {
            self.offer(star + 2);
        }
        self.names_from(star, None, is_type);
    }

    fn export_declaration(&mut self, from: usize) {
        let mut at = from;
        while self.is_modifier(at) {
            at += 1;
        }
        let first = self.code(at + 1);
        let declares_variables = matches!(self.code(at), word::CONST | word::LET | word::VAR);
        if first.is_any(b"{[") {
            let mut depth = 0usize;
            for index in at + 1..self.tokens.len() {
                let code = self.code(index);
                if code.opens() {
                    depth += 1;
                } else if code.closes() {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                } else if code.is_word() {
                    self.offer(index);
                }
            }
        } else if first == word::ENUM {
            self.offer(at + 2);
        } else {
            self.offer(at + 1 + usize::from(first.is(b'*')));
            self.exports_list = declares_variables;
        }
    }

    fn is_modifier(&self, index: usize) -> bool {
        matches!(self.code(index), word::ASYNC | word::DECLARE) || self.text(index) == b"abstract"
    }

    /// Notes what a statement at the top level defines, if it is one thing.
    fn define(&mut self, index: usize) {
        let is_exported = self.code(index) == word::EXPORT;
        let mut at = index + usize::from(is_exported);
        while self.is_modifier(at) {
            at += 1;
        }
        let mut name = at + 1;
        let kind = match self.code(at) {
            word::FUNCTION => {
                name += usize::from(self.code(name).is(b'*'));
                Kind::Function
            }
            word::CLASS => Kind::Class,
            word::CONST if self.code(name) == word::ENUM => {
                name += 1;
                Kind::Type
            }
            word::CONST | word::LET | word::VAR => Kind::Constant,
            word::ENUM | word::INTERFACE | word::TYPE => Kind::Type,
            _ => return,
        };
        if self.code(name).is_word() && !self.code(name).is_listed() {
            self.definition = Some((name, kind, is_exported));
        }
    }

    fn finish_definition(&mut self, end: usize) {
        let Some((name, kind, is_public)) = self.definition.take() else {
            return;
        };
        if self.names.are_all_within(self.code(name), name, end) {
            let kind = match kind {
                Kind::Constant if self.is_function_value(name) => Kind::Function,
                kind => kind,
            };
            let spot = self.spots.locate(self.tokens[name].start());
            self.links
                .leave_unused(spot, self.text(name), kind, is_public);
        }
    }

    fn is_function_value(&self, name: usize) -> bool {
        self.code(name + 1).is(b'=')
            && (self.code(name + 2).is(b'(') || self.code(name + 2) == word::ASYNC)
    }
}
