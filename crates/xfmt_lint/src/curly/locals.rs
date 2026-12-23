use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
    fix::Edit,
};

use super::{Analysis, unused::FACTORIES};

/// The names that a file declares, while its tokens go by.
#[derive(Default)]
pub(super) struct Locals {
    /// One past the last token that reads each name.
    reads: Vec<u32>,
    open: Vec<u32>,
    /// The names of the blocks that are still open, innermost last.
    pending: Vec<Local>,
    /// The names that `var` makes visible outside their block.
    hoisted: Vec<Local>,
    lists: Vec<List>,
    brackets: Vec<usize>,
    unused: Vec<Local>,
    /// The first token that is not read yet.
    next: usize,
}

#[derive(Debug, Clone, Copy)]
struct Local {
    token: usize,
    /// One past the bracket that opens the block, or zero for the whole file.
    block: u32,
    kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Name,
    Caught,
}

/// A declaration that may go on with another name after a comma.
#[derive(Debug, Clone, Copy)]
struct List {
    block: u32,
    is_var: bool,
}

impl Locals {
    pub(super) fn clear(&mut self, codes: usize) {
        self.next = 0;
        self.reads.clear();
        self.reads.resize(codes, 0);
        self.open.clear();
        self.pending.clear();
        self.hoisted.clear();
        self.lists.clear();
        self.unused.clear();
    }

    pub(super) fn is_empty(&self) -> bool {
        self.unused.is_empty()
    }

    fn block(&self) -> u32 {
        self.open.last().copied().unwrap_or_default()
    }

    fn read(&mut self, code: Code, index: usize) {
        if let Some(last) = self.reads.get_mut(code.0 as usize) {
            *last = position(index);
        }
    }

    fn close(&mut self, block: u32, tokens: &[crate::token::Token]) {
        while self.lists.pop_if(|list| list.block == block).is_some() {}
        while let Some(local) = self.pending.pop_if(|local| local.block == block) {
            let code = tokens[local.token].code();
            let last = self.reads.get(code.0 as usize).copied();
            if last.is_some_and(|last| last <= block) {
                self.unused.push(local);
            }
        }
    }
}

fn position(index: usize) -> u32 {
    u32::try_from(index + 1).unwrap_or(u32::MAX)
}

impl Analysis<'_> {
    /// Notes what a token reads or declares. Members are left out.
    #[inline]
    pub(super) fn track_local(&mut self, at: usize, code: Code) {
        if at < self.usage.locals.next {
            return;
        }
        if code.is_word() {
            self.usage.locals.next = self.note_local(at, code);
            return;
        }
        match u8::try_from(code.0) {
            Ok(b'(' | b'[' | b'{') => self.usage.locals.open.push(position(at)),
            Ok(b')' | b']' | b'}') => {
                if let Some(block) = self.usage.locals.open.pop() {
                    self.usage.locals.close(block, self.tokens);
                }
            }
            Ok(b',' | b';' | b'<') => {
                if let Some(next) = self.continue_list(at, code) {
                    self.usage.locals.next = next;
                }
            }
            _ => {}
        }
    }

    /// Finds the names that nothing reads in the block that declares them.
    pub(super) fn find_unused_locals(&mut self) {
        if self.is_declaration_file() || self.usage.is_read_by_text() {
            return;
        }
        self.usage.locals.close(0, self.tokens);
        self.usage.locals.pending = std::mem::take(&mut self.usage.locals.hoisted);
        self.usage.locals.close(0, self.tokens);
    }

    fn continue_list(&mut self, comma: usize, code: Code) -> Option<usize> {
        let block = self.usage.locals.block();
        let list = *self.usage.locals.lists.last()?;
        if list.block != block {
            return None;
        }
        let next = comma + 1;
        let is_next = self.code(next).is_any(b"{[") || self.code(next + 1).is_any(b"=;:,");
        if !code.is(b',') || !is_next {
            self.usage.locals.lists.pop();
            return None;
        }
        Some(self.declare_pattern(next, list))
    }

    /// Notes what a word reads or declares, and returns the token to go on with.
    fn note_local(&mut self, at: usize, code: Code) -> usize {
        let next = self.code(at + 1);
        let ends_list = self.starts_line(at)
            && self.usage.locals.lists.last().is_some_and(|list| {
                let previous = self.previous(at);
                list.block == self.usage.locals.block()
                    && (previous.is_word() || previous.is_string() || previous.is_any(b")]}"))
            });
        if ends_list {
            self.usage.locals.lists.pop();
        }
        if code.is_listed()
            && let Some(next) = self.declare(at, code, next)
        {
            return next;
        }
        let is_idle = match next {
            Code::UPDATE => self.starts_statement(at),
            _ if next.is(b'=') => self.starts_statement(at),
            _ => next.is(b':') && self.previous(at).is_any(b"{,(;"),
        };
        if !is_idle {
            self.usage.locals.read(code, at);
        }
        at + 1
    }

    /// Notes what a keyword declares, and returns the token to go on with.
    fn declare(&mut self, at: usize, code: Code, next: Code) -> Option<usize> {
        match code {
            word::CONST | word::LET | word::VAR
                if (next.is_word() || next.is_any(b"{["))
                    && next != word::ENUM
                    && self.previous(at) != word::AS =>
            {
                return Some(self.declare_list(at, code == word::VAR));
            }
            word::FUNCTION | word::CLASS | word::ENUM | word::INTERFACE | word::TYPE
                if next.is_word() =>
            {
                return Some(self.declare_entity(at, code));
            }
            word::CATCH if next.is(b'(') => return Some(self.declare_caught(at)),
            word::DECLARE if next.is_word() => {
                let body = (at + 2..at + 8).find(|&body| self.code(body).is(b'{'));
                let is_scope = matches!(self.text(at + 1), "global" | "module" | "namespace");
                if let Some(close) = body.and_then(|body| self.close_of(body))
                    && is_scope
                {
                    self.read_all(at..close);
                    return Some(close + 1);
                }
            }
            _ => {}
        }
        None
    }

    pub(super) fn starts_statement(&self, index: usize) -> bool {
        let previous = self.previous(index);
        previous.is_any(b";{})") || matches!(previous, Code::NONE | word::ELSE)
    }

    fn declare_list(&mut self, keyword: usize, is_var: bool) -> usize {
        let block = self.usage.locals.block();
        let is_open = block == 0 || self.code(block as usize - 1).is(b'{');
        if !is_open || matches!(self.previous(keyword), word::EXPORT | word::DECLARE) {
            return keyword + 1;
        }
        let list = List { block, is_var };
        self.usage.locals.lists.push(list);
        self.declare_pattern(keyword + 1, list)
    }

    fn declare_entity(&mut self, keyword: usize, code: Code) -> usize {
        let mut first = keyword;
        while matches!(self.previous(first), word::ASYNC | word::CONST)
            || (code == word::CLASS && self.text(first.wrapping_sub(1)) == "abstract")
        {
            first -= 1;
        }
        let block = self.usage.locals.block();
        let name = keyword + 1;
        let after = self.code(name + 1);
        let is_known = match code {
            word::FUNCTION => after.is_any(b"(<"),
            word::CLASS => after.is_any(b"{<") || matches!(after, word::EXTENDS | word::IMPLEMENTS),
            word::TYPE => block == 0 && after.is_any(b"=<"),
            word::INTERFACE => block == 0 && (after.is_any(b"{<") || after == word::EXTENDS),
            _ => after.is(b'{'),
        };
        let is_statement = self.starts_statement(first)
            && (self.starts_line(first) || !self.previous(first).is(b')'))
            && (block == 0 || self.code(block as usize - 1).is(b'{'));
        if is_known && is_statement {
            self.add_local(name, block, Kind::Name);
            return name + 1;
        }
        keyword + 1
    }

    fn declare_caught(&mut self, at: usize) -> usize {
        let is_name = self.code(at + 2).is_word();
        let close = at + 3;
        if is_name
            && let Some(close) = self
                .close_of(at + 1)
                .filter(|&end| end == close || self.code(close).is(b':'))
            && self.code(close + 1).is(b'{')
        {
            self.add_local(at + 2, position(close + 1), Kind::Caught);
            return close + 1;
        }
        at + 1
    }

    fn add_local(&mut self, token: usize, block: u32, kind: Kind) {
        let is_ignored = self.text(token).starts_with('_');
        let locals = &mut self.usage.locals;
        if is_ignored {
            return;
        }
        let list = if block == 0 && !locals.open.is_empty() {
            &mut locals.hoisted
        } else {
            &mut locals.pending
        };
        list.push(Local { token, block, kind });
    }

    /// Declares the names of `a`, `{ a, b: c = d }` or `[a, b]`.
    fn declare_pattern(&mut self, from: usize, list: List) -> usize {
        let block = if list.is_var { 0 } else { list.block };
        if !self.code(from).is_any(b"{[") {
            if self.code(from).is_word() {
                self.add_local(from, block, Kind::Name);
                return from + 1;
            }
            return from;
        }
        let Some(end) = self.close_of(from) else {
            return from;
        };
        let has_rest = (from..end).any(|at| {
            self.code(at).is(b'.') && self.code(at + 1).is(b'.') && self.code(at + 2).is(b'.')
        });
        self.usage.locals.brackets.clear();
        let mut at = from;
        while at <= end {
            let code = self.code(at);
            let key = (code.is(b'[') && self.previous(at).is_any(b"{,"))
                .then(|| self.close_of(at))
                .flatten()
                .filter(|&close| self.code(close + 1).is(b':'));
            if let Some(close) = key {
                self.read_all(at..close);
                at = close + 1;
                continue;
            }
            if code.is(b'=') {
                at += 1;
                while at < end && !self.code(at).is_any(b",]}") {
                    let next = self.close_of(at).unwrap_or(at) + 1;
                    self.read_all(at..next);
                    at = next;
                }
                continue;
            }
            if code.is_any(b"{[") {
                self.usage.locals.brackets.push(at);
            } else if code.is_any(b"}]") {
                self.usage.locals.brackets.pop();
            } else if code.is_word() && !self.code(at + 1).is(b':') {
                let open = self.usage.locals.brackets.last();
                let is_list = open.is_some_and(|&open| self.code(open).is(b'['));
                let is_rest = self.previous(at).is(b'.');
                let is_reported = if is_list {
                    self.code(at + 1).is(b']')
                } else {
                    let is_shared = self.code(at + 1).is(b'=') && self.text(at + 2) == "$bindable";
                    !is_shared && (is_rest || !has_rest)
                };
                if is_reported {
                    self.add_local(at, block, Kind::Name);
                } else {
                    self.usage.locals.read(code, at);
                }
            }
            at += 1;
        }
        end + 1
    }

    fn read_all(&mut self, range: Range<usize>) {
        for index in range {
            self.usage.locals.read(self.tokens[index].code(), index);
        }
    }

    pub(super) fn report_unused_locals(&mut self, is_module: bool) {
        let mut unused = std::mem::take(&mut self.usage.locals.unused);
        unused.sort_unstable_by_key(|local| (local.block, self.code(local.token), local.token));
        unused.dedup_by_key(|local| (local.block, self.code(local.token)));
        let has_jsx = self.input.syntax.grammar.has_jsx();
        for local in &unused {
            let name = self.text(local.token);
            let is_hidden = self.is_named_elsewhere(local.token)
                || (local.block == 0 && !is_module)
                || (has_jsx && FACTORIES.contains(&name));
            if is_hidden {
                continue;
            }
            if local.kind == Kind::Caught {
                self.report_caught(local);
            } else {
                let message = format!(
                    "`{name}` is never used. Delete it, or keep only the call if that does something."
                );
                self.report(Rule::UnusedVariable, local.token, message);
            }
        }
        self.usage.locals.unused = unused;
    }

    fn report_caught(&mut self, local: &Local) {
        let name = self.text(local.token);
        let message = format!("`{name}` is never used. Write `catch {{` without it.");
        let range =
            self.tokens[local.token - 1].start()..self.tokens[local.block as usize - 1].start();
        let edits = if self.input.layout.has_comment(range.clone()) {
            Vec::new()
        } else {
            vec![Edit::delete(range.start, range.end)]
        };
        self.report_with(Rule::UnusedVariable, local.token, message, edits);
    }
}
