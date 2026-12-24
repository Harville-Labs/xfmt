use xfmt_format::go::{At, File, Id, Kind, Node};

use crate::interner::{WordMap, WordSet};

const LOCKS: &[&str] = &["Mutex", "RWMutex", "WaitGroup", "Once", "Cond"];

pub(super) fn text<'a>(source: &'a str, file: &File, at: At) -> &'a str {
    let token = file.tokens()[at.index()];
    &source[token.start as usize..token.end as usize]
}

/// What the top level of a file declares.
pub(super) struct Names<'a> {
    source: &'a str,
    file: &'a File,
    /// The path of each package by the name it has here.
    packages: WordMap<'a, &'a str>,
    /// The structs that hold a lock.
    locked: WordSet<'a>,
    constants: WordSet<'a>,
    functions: WordSet<'a>,
}

impl<'a> Names<'a> {
    pub(super) fn read(source: &'a str, file: &'a File) -> Self {
        let mut names = Self {
            source,
            file,
            packages: WordMap::default(),
            locked: WordSet::default(),
            constants: WordSet::default(),
            functions: WordSet::default(),
        };
        let tree = &file.tree;
        for &declaration in tree.items(tree.declarations) {
            if let Node::Group { specs, .. } = tree.node(declaration) {
                let keyword = file.tokens()[tree.first(declaration).index()].kind;
                for &spec in tree.items(specs) {
                    names.add(keyword, spec);
                }
            } else if let Node::Method { name, .. } = tree.node(declaration) {
                names.functions.insert(names.text(name));
            }
        }
        names
    }

    fn text(&self, at: At) -> &'a str {
        text(self.source, self.file, at)
    }

    fn add(&mut self, keyword: Kind, spec: Id) {
        let tree = &self.file.tree;
        match tree.node(spec) {
            Node::Import { name, path, .. } => {
                let path = self.text(path);
                let path = &path[1..path.len() - 1];
                let name = name.map_or_else(|| default_name(path), |name| self.text(name));
                self.packages.insert(name, path);
            }
            Node::Values { names, .. } if keyword == Kind::Const => {
                for &name in tree.items(names) {
                    self.constants.insert(self.text(tree.first(name)));
                }
            }
            Node::Type { of, .. } => {
                if let Node::Struct { fields, .. } = tree.node(of) {
                    let mut fields = tree.items(fields).iter();
                    let holds_lock = fields.any(|&field| match tree.node(field) {
                        Node::Field { of, .. } => self.is_lock(of),
                        _ => false,
                    });
                    if holds_lock {
                        self.locked.insert(self.text(tree.first(spec)));
                    }
                }
            }
            _ => {}
        }
    }

    /// Whether the last result is an `error`.
    pub(super) fn returns_error(&self, signature: Id) -> bool {
        let tree = &self.file.tree;
        let Node::Signature {
            results: Some(results),
            ..
        } = tree.node(signature)
        else {
            return false;
        };
        let Node::Parameters { fields, .. } = tree.node(results) else {
            return false;
        };
        tree.items(fields).last().is_some_and(|&field| {
            matches!(tree.node(field), Node::Field { of, .. }
                if tree.node(of) == Node::Name && self.text(tree.first(of)) == "error")
        })
    }

    /// Whether this is the type of a lock from `sync`, and not a pointer to it.
    pub(super) fn is_lock(&self, of: Id) -> bool {
        match self.file.tree.node(of) {
            Node::Selector { target, name } => {
                self.text(self.file.tree.first(target)) == "sync"
                    && LOCKS.contains(&self.text(name))
            }
            _ => false,
        }
    }

    /// Whether this names a struct in this file that holds a lock.
    pub(super) fn holds_lock(&self, of: Id) -> bool {
        self.file.tree.node(of) == Node::Name
            && self.locked.contains(self.text(self.file.tree.first(of)))
    }

    pub(super) fn imports(&self, path: &str) -> bool {
        self.packages.values().any(|&imported| imported == path)
    }

    pub(super) fn package(&self, name: &str) -> Option<&'a str> {
        self.packages.get(name).copied()
    }

    /// Whether this file has a function or a method with this name.
    pub(super) fn is_function(&self, name: &str) -> bool {
        self.functions.contains(name)
    }

    pub(super) fn is_constant(&self, name: &str) -> bool {
        self.constants.contains(name)
    }
}

/// The name that a package most likely has, which leaves out versions as in `a/b/v2`.
fn default_name(path: &str) -> &str {
    let is_version = |part: &str| {
        part.strip_prefix('v')
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
    };
    let mut parts = path.rsplit('/').filter(|part| !is_version(part));
    let name = parts.next().unwrap_or(path);
    name.split('.').next().unwrap_or(name)
}
