//! What a file takes from other modules, and what it offers them.

use crate::interner::stable_hash;

use super::{Spot, cut, names::short};

/// An import of another module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    pub spot: Spot,
    pub kind: LinkKind,
    /// Whether the code is ready for the module to be missing, or only a type checker reads it.
    pub is_optional: bool,
    pub moment: Moment,
    from: (u32, u32),
    wanted: (u32, u32),
}

/// When the code of an imported module runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// While the file that imports it starts.
    Start,
    /// When a function asks for it.
    Later,
    /// Never, because only a type checker reads the import.
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// `import a`, or `import "a"`.
    Module,
    /// `import * as a from "b"`, where `a` is handed on whole, so that any export can be used.
    Whole,
    /// `from a import b`, or `import { b } from "a"`.
    Names,
    /// `export * from "a"`, or `from a import *`.
    Everything,
    /// The text can be a pattern, or a path that is only looked at.
    Mention,
}

/// A name that an import asks a module for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    pub spot: Spot,
    pub name: u32,
    text: (u32, u32),
}

/// A name that a file defines at its top level and uses nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Definition {
    pub spot: Spot,
    pub name: u32,
    pub kind: Kind,
    /// Whether other files can use it without going against its author's wish.
    pub is_public: bool,
    text: (u32, u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Function,
    Class,
    Constant,
    Type,
}

/// Imports and exports of one file.
#[derive(Debug, Clone, Default)]
pub struct Links {
    pub links: Vec<Link>,
    pub unused: Vec<Definition>,
    /// The names that other files can import, sorted.
    pub exports: Vec<u32>,
    /// Whether there can be more exports than those.
    pub has_open_exports: bool,
    /// The modules that `declare module "a"` describes.
    pub declared: Vec<Box<str>>,
    wanted: Vec<Wanted>,
    text: String,
}

impl Links {
    /// The module as the import writes it.
    pub fn from(&self, link: &Link) -> &str {
        self.text(link.from)
    }

    /// The name of a definition as the file writes it.
    pub fn name(&self, definition: &Definition) -> &str {
        self.text(definition.text)
    }

    /// The name that an import asks for, or gives to the default export.
    pub fn wanted_name(&self, wanted: &Wanted) -> &str {
        self.text(wanted.text)
    }

    fn text(&self, (start, end): (u32, u32)) -> &str {
        let range = start as usize..end as usize;
        self.text.get(range).unwrap_or_default()
    }

    pub fn wanted(&self, link: &Link) -> &[Wanted] {
        let range = link.wanted.0 as usize..link.wanted.1 as usize;
        self.wanted.get(range).unwrap_or_default()
    }

    pub fn exports(&self, name: u32) -> bool {
        self.has_open_exports || self.exports.binary_search(&name).is_ok()
    }

    pub(super) fn cut(&mut self) {
        cut(&mut self.links);
        cut(&mut self.unused);
        cut(&mut self.exports);
        cut(&mut self.wanted);
        self.text = self.text.as_str().to_owned();
    }

    pub(super) fn add(
        &mut self,
        spot: Spot,
        kind: LinkKind,
        from: impl IntoIterator<Item = char>,
        is_optional: bool,
        moment: Moment,
    ) {
        let start = narrow(self.text.len());
        self.text.extend(from);
        let wanted = narrow(self.wanted.len());
        self.links.push(Link {
            spot,
            kind,
            is_optional,
            moment,
            from: (start, narrow(self.text.len())),
            wanted: (wanted, wanted),
        });
    }

    /// Adds a definition that its file doesn't use.
    pub(super) fn leave_unused(&mut self, spot: Spot, name: &[u8], kind: Kind, is_public: bool) {
        let text = self.keep(name);
        self.unused.push(Definition {
            spot,
            name: short(stable_hash(name)),
            kind,
            is_public,
            text,
        });
    }

    fn keep(&mut self, text: &[u8]) -> (u32, u32) {
        let start = narrow(self.text.len());
        self.text.push_str(&String::from_utf8_lossy(text));
        (start, narrow(self.text.len()))
    }

    /// Adds a name to the import that was added last.
    pub(super) fn want(&mut self, spot: Spot, name: u32, text: &[u8]) {
        let text = self.keep(text);
        self.wanted.push(Wanted { spot, name, text });
        if let Some(link) = self.links.last_mut() {
            link.wanted.1 = narrow(self.wanted.len());
        }
    }
}

fn narrow(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
