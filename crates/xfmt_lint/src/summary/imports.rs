//! What Go and Rust files import. Only layers ask for it, as nothing else needs to know.

use std::collections::HashSet;

use crate::{
    code::{Code, word},
    token::Token,
};

use super::{
    Script, Spots, code_at, go,
    links::{LinkKind, Links, Moment},
    names::name_hash,
};

const DEEPEST_PATH: usize = 32;
const LONGEST_ATTRIBUTE: usize = 256;

pub(super) fn read(script: Script, tokens: &[Token]) -> Links {
    match script.syntax.name {
        "Go" => read_go(script, tokens),
        "Rust" => Reader::new(script, tokens).read(),
        _ => Links::default(),
    }
}

fn read_go(script: Script, tokens: &[Token]) -> Links {
    let mut links = Links::default();
    let mut spots = Spots::new(script.source, script.start);
    go::each_import(script.source, tokens, |start, from| {
        let spot = spots.locate(start);
        links.add(spot, LinkKind::Module, from.chars(), false, Moment::Start);
    });
    links
}

/// A module in braces inside the file.
struct Inline {
    depth: usize,
}

/// Reads the paths of a Rust file, both in `use` and in the code.
struct Reader<'a> {
    script: Script<'a>,
    tokens: &'a [Token],
    spots: Spots<'a>,
    links: Links,
    inline: Vec<Inline>,
    /// The names that a `use` brings in, which paths can start with.
    bound: HashSet<&'a [u8]>,
    /// The modules that the file declares.
    modules: HashSet<&'a [u8]>,
    seen: HashSet<String>,
}

impl<'a> Reader<'a> {
    fn new(script: Script<'a>, tokens: &'a [Token]) -> Self {
        Self {
            script,
            tokens,
            spots: Spots::new(script.source, script.start),
            links: Links::default(),
            inline: Vec::new(),
            bound: HashSet::new(),
            modules: HashSet::new(),
            seen: HashSet::new(),
        }
    }

    fn read(mut self) -> Links {
        self.note_names();
        let mut depth = 0usize;
        let mut index = 0;
        while index < self.tokens.len() {
            let code = self.code(index);
            if let Some(end) = self.end_of_test(index) {
                index = end;
                continue;
            }
            if code.opens() {
                depth += 1;
                if code.is(b'{') && index > 1 && self.text(index - 2) == b"mod" {
                    self.inline.push(Inline { depth });
                }
            } else if code.closes() {
                if self
                    .inline
                    .last()
                    .is_some_and(|inline| inline.depth == depth)
                {
                    self.inline.pop();
                }
                depth = depth.saturating_sub(1);
            } else if self.is_use(index) {
                index = self.follow_use(index + 1);
                continue;
            } else if code.is_word() && self.is_path(index) {
                index = self.follow_path(index);
                continue;
            }
            index += 1;
        }
        self.links
    }

    fn code(&self, index: usize) -> Code {
        code_at(self.tokens, index)
    }

    fn text(&self, index: usize) -> &'a [u8] {
        let token = self.tokens.get(index);
        token.map_or(b"", |token| token.text(self.script.source))
    }

    fn before(&self, index: usize) -> Code {
        index
            .checked_sub(1)
            .map_or(Code::NONE, |index| self.code(index))
    }

    fn is_use(&self, index: usize) -> bool {
        self.text(index) == b"use"
            && (self.tokens[index].starts_line()
                || self.before(index).is_any(b";{})]")
                || (index > 0 && self.text(index - 1) == b"pub"))
    }

    fn has_colons(&self, index: usize) -> bool {
        self.code(index).is(b':') && self.code(index + 1).is(b':')
    }

    fn is_path(&self, index: usize) -> bool {
        self.has_colons(index + 1)
            && self.code(index + 3).is_word()
            && !self.before(index).is_any(b".:")
    }

    fn note_names(&mut self) {
        for index in 0..self.tokens.len() {
            if self.text(index) == b"mod" && self.code(index + 1).is_word() {
                self.modules.insert(self.text(index + 1));
            } else if self.is_use(index) {
                let mut at = index + 1;
                while at < self.tokens.len() && !self.code(at).is(b';') {
                    if self.code(at).is_word() && self.code(at + 1).is_any(b",;}") {
                        self.bound.insert(self.text(at));
                    }
                    at += 1;
                }
            }
        }
    }

    /// The end of an item that is only compiled for tests, if one starts here.
    fn end_of_test(&self, index: usize) -> Option<usize> {
        if !self.code(index).is(b'#') || !self.code(index + 1).is(b'[') {
            return None;
        }
        let close = self.close_within(index + 1, LONGEST_ATTRIBUTE)?;
        let has = |name: &[u8]| (index + 2..close).any(|at| self.text(at) == name);
        let is_condition = self.code(index + 2) == word::CFG && !has(b"not");
        let is_test = self.code(close - 1) == word::TEST;
        if !has(b"test") || !(is_condition || is_test) {
            return None;
        }
        let mut at = close + 1;
        while at < self.tokens.len() {
            let code = self.code(at);
            let is_end = code.is_any(b"{;");
            if code.opens() {
                let close = self.close_within(at, self.tokens.len());
                at = close.unwrap_or(self.tokens.len());
            }
            at += 1;
            if is_end {
                break;
            }
        }
        Some(at.min(self.tokens.len()))
    }

    fn close_within(&self, open: usize, most: usize) -> Option<usize> {
        let mut depth = 0usize;
        let end = self.tokens.len().min(open.saturating_add(most));
        for index in open..end {
            let code = self.code(index);
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
        }
        None
    }

    /// Notes each path in `use a::{b, c::d};`, and returns the end of the statement.
    fn follow_use(&mut self, start: usize) -> usize {
        let mut path: Vec<&[u8]> = Vec::new();
        let mut outer = Vec::new();
        let mut first = start;
        let mut at = start;
        while at < self.tokens.len() {
            let code = self.code(at);
            if code.is(b'{') {
                outer.push(path.len());
            } else if code.is_any(b",};") {
                if self.before(at).is_word() || self.before(at).is(b'*') {
                    self.note_leaf(first, at - 1, &path);
                }
                path.truncate(outer.last().copied().unwrap_or(0));
                if code.is(b'}') {
                    outer.pop();
                } else if code.is(b';') {
                    return at + 1;
                }
            } else if code == word::AS {
                at += 1;
            } else if code.is_word() || code.is(b'*') {
                if path.len() == outer.last().copied().unwrap_or(0) {
                    first = at;
                }
                if path.len() < DEEPEST_PATH {
                    path.push(self.text(at));
                }
            }
            at += 1;
        }
        at
    }

    fn note_leaf(&mut self, first: usize, last: usize, path: &[&[u8]]) {
        let (path, kind) = match path {
            [rest @ .., b"*"] => (rest, LinkKind::Everything),
            [rest @ .., b"self"] if !rest.is_empty() => (rest, LinkKind::Names),
            _ => (path, LinkKind::Names),
        };
        self.note(first, path, kind, Some(last));
    }

    /// Notes a path such as `a::b::c` in the code, and returns its end.
    fn follow_path(&mut self, start: usize) -> usize {
        let mut path = vec![self.text(start)];
        let mut at = start + 1;
        while self.has_colons(at) && self.code(at + 2).is_word() {
            if path.len() < DEEPEST_PATH {
                path.push(self.text(at + 2));
            }
            at += 3;
        }
        let first = path[0];
        let is_module = first.first().is_some_and(u8::is_ascii_lowercase);
        if is_module && !self.bound.contains(first) {
            self.note(start, &path, LinkKind::Names, None);
        }
        at
    }

    /// Adds a path as the file itself could write it, outside of the modules in it.
    fn note(&mut self, first: usize, path: &[&[u8]], kind: LinkKind, name: Option<usize>) {
        let ups = path.iter().take_while(|part| **part == b"super").count();
        let is_own = path.first().is_some_and(|part| *part == b"self");
        let depth = self.inline.len();
        let rest = &path[ups + usize::from(is_own)..];
        let is_module = rest
            .first()
            .is_some_and(|part| self.modules.contains(*part));
        let mut parts: Vec<&[u8]> = Vec::with_capacity(path.len() + 1);
        if ups > 0 || is_own {
            if ups < depth {
                return;
            }
            let above = std::iter::repeat_n(&b"super"[..], ups - depth);
            parts.push(b"self");
            parts.extend(above);
        } else if is_module && depth == 0 {
            parts.push(b"self");
        }
        parts.extend(rest);
        let written = String::from_utf8_lossy(&parts.join(&b"::"[..])).into_owned();
        if name.is_none() && !self.seen.insert(written.clone()) {
            return;
        }
        let spot = self.spots.locate(self.tokens[first].start());
        self.links
            .add(spot, kind, written.chars(), false, Moment::Start);
        if let Some(name) = name.map(|name| self.text(name))
            && kind == LinkKind::Names
        {
            self.links.want(spot, name_hash(name), name);
        }
    }
}
