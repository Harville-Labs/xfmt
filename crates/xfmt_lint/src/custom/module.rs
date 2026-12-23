//! Modules that some files may not import.

use std::path::{Component, Path};

use memchr::memmem::Finder;

use crate::{
    code::word,
    summary::{LinkKind, Links, Spot, name_hash},
    token::Token,
};

/// A module, which covers everything below it.
#[derive(Debug)]
pub(super) struct Module {
    parts: Vec<Box<str>>,
    /// Whether it is a path from the root of the repository, which relative imports lead to.
    is_path: bool,
    /// The last part, which a file has to have to import it.
    needle: Finder<'static>,
}

/// An import and the file that it is in.
struct Import<'a> {
    /// The names of the folders that the file is in.
    folder: &'a [&'a str],
    from: &'a str,
    is_python: bool,
}

impl Module {
    pub(super) fn read(text: &str, is_python: bool) -> Result<Self, String> {
        let is_part =
            |byte: u8| byte >= 0x80 || byte.is_ascii_graphic() && !b"*\"'`;,(){}".contains(&byte);
        let written = text.strip_suffix('/').unwrap_or(text);
        let name = written.strip_prefix('/');
        let is_path = name.is_some();
        let name = name.unwrap_or(written);
        if name.is_empty() || !name.bytes().all(is_part) || name.starts_with(['.', '/']) {
            return Err(
                "isn't a module. Write it as the code imports it, such as `acme.billing` or \
                 `@acme/billing`. For relative imports, write the path from the root of the \
                 repository, such as `/src/billing`"
                    .to_owned(),
            );
        }
        let parts: Vec<Box<str>> = split(name, is_python).map(Into::into).collect();
        let last = parts.last().map_or(name, |last| last);
        Ok(Self {
            needle: Finder::new(last).into_owned(),
            parts,
            is_path,
        })
    }

    pub(super) fn can_be_in(&self, source: &[u8]) -> bool {
        self.needle.find(source).is_some()
    }

    fn covers<'a>(&self, parts: impl IntoIterator<Item = &'a str>) -> bool {
        let mut parts = parts.into_iter();
        self.parts.iter().all(|own| parts.next() == Some(&**own))
    }

    /// Whether an import takes something from the module. `name` is the hash of a name that it asks
    /// for, which can be a module too.
    fn covers_import(&self, import: &Import, name: Option<u32>) -> bool {
        let last = self.parts.last().map(|last| &**last);
        let name = last.filter(|last| name == Some(name_hash(last.as_bytes())));
        if !import.from.starts_with('.') {
            return !self.is_path && self.covers(split(import.from, import.is_python).chain(name));
        }
        let Some(mut parts) = import.resolve() else {
            return false;
        };
        parts.extend(name);
        if self.is_path {
            return self.covers(parts);
        }
        let is_below = |start| self.covers(parts.iter().skip(start).copied());
        import.is_python && self.parts.len() > 1 && (0..import.folder.len()).any(is_below)
    }
}

impl<'a> Import<'a> {
    /// Finds where a relative import leads, from the root of the repository.
    fn resolve(&self) -> Option<Vec<&'a str>> {
        let mut parts = self.folder.to_vec();
        if self.is_python {
            let below = self.from.trim_start_matches('.');
            for _ in 1..self.from.len() - below.len() {
                parts.pop()?;
            }
            parts.extend(split(below, true));
            return Some(parts);
        }
        for part in self.from.split('/') {
            match part {
                "." | "" => {}
                ".." => {
                    parts.pop()?;
                }
                _ => parts.push(part),
            }
        }
        if let Some(last) = parts.last_mut() {
            *last = last.split_once('.').map_or(*last, |(name, _)| name);
        }
        Some(parts)
    }
}

fn split(text: &str, is_python: bool) -> impl Iterator<Item = &str> {
    text.split(move |letter| letter == '/' || (is_python && letter == '.'))
        .filter(|part| !part.is_empty())
}

/// The imports of a file, as xfmt knows them.
pub(super) struct Imports<'a> {
    pub(super) path: &'a Path,
    pub(super) source: &'a [u8],
    pub(super) links: &'a Links,
    pub(super) is_python: bool,
}

impl Imports<'_> {
    /// Hands over where the file imports one of the modules.
    pub(super) fn find(&self, modules: &[Module], mut found: impl FnMut(usize)) {
        let folder = self.path.parent().into_iter().flat_map(Path::components);
        let folder = folder.filter_map(|part| match part {
            Component::Normal(name) => name.to_str(),
            _ => None,
        });
        let folder: Vec<&str> = folder.collect();
        let mut offsets = Offsets::new(self.source);
        let links = self.links.links.iter();
        for link in links.filter(|link| link.kind != LinkKind::Mention) {
            let import = Import {
                folder: &folder,
                from: self.links.from(link),
                is_python: self.is_python,
            };
            let is_forbidden = |name| {
                let mut modules = modules.iter();
                modules.any(|module| module.covers_import(&import, name))
            };
            if is_forbidden(None) {
                found(offsets.find(link.spot));
                continue;
            }
            let names = self.links.wanted(link).iter().filter(|_| self.is_python);
            for wanted in names.filter(|wanted| is_forbidden(Some(wanted.name))) {
                found(offsets.find(wanted.spot));
            }
        }
    }
}

/// Hands over where a Go file imports one of the modules.
pub(super) fn find_in_go(
    modules: &[Module],
    source: &[u8],
    tokens: &[Token],
    mut found: impl FnMut(usize),
) {
    let mut is_import = false;
    for token in tokens {
        let code = token.code();
        if token.starts_line() && code == word::IMPORT {
            is_import = true;
        } else if matches!(code, word::FUNC | word::TYPE | word::VAR | word::CONST) {
            return;
        } else if is_import && code.is_string() {
            let text = String::from_utf8_lossy(token.text(source));
            let from = text.trim_matches(['"', '`']);
            if modules
                .iter()
                .any(|module| module.covers(split(from, false)))
            {
                found(token.start());
            }
        }
    }
}

/// Turns places back into offsets. It is quick if they are in order.
struct Offsets<'a> {
    source: &'a [u8],
    at: usize,
    spot: Spot,
}

impl<'a> Offsets<'a> {
    const START: Spot = Spot { line: 1, column: 1 };

    fn new(source: &'a [u8]) -> Self {
        Self {
            source,
            at: 0,
            spot: Self::START,
        }
    }

    fn find(&mut self, spot: Spot) -> usize {
        if spot < self.spot {
            *self = Self::new(self.source);
        }
        while let Some(byte) = self.source.get(self.at) {
            if self.spot >= spot && byte & 0xC0 != 0x80 {
                break;
            }
            self.at += 1;
            if *byte == b'\n' {
                self.spot.line += 1;
                self.spot.column = 1;
            } else if self
                .source
                .get(self.at)
                .is_some_and(|next| next & 0xC0 != 0x80)
            {
                self.spot.column += 1;
            }
        }
        self.at
    }
}
