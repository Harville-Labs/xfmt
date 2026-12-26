//! Finds what each name in a file stands for.

use xfmt_format::luau::{Id, Kind, Node, Tree};

use crate::interner::WordMap;

const GLOBAL: u32 = u32::MAX;
const NOTHING: u32 = u32::MAX - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Declared {
    Local,
    Function,
    /// A parameter, or a name of a loop.
    Given,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Variable {
    pub(super) token: u32,
    pub(super) declared: Declared,
    pub(super) statement: Id,
    pub(super) is_read: bool,
    pub(super) is_set: bool,
}

/// A name that nothing in the file declares.
#[derive(Debug, Clone, Copy)]
pub(super) struct Global {
    pub(super) token: u32,
    pub(super) is_set: bool,
}

#[derive(Default)]
pub(super) struct Names {
    pub(super) variables: Vec<Variable>,
    pub(super) globals: Vec<Global>,
    /// What each token stands for: a variable, `GLOBAL` or `NOTHING`.
    owners: Vec<u32>,
}

impl Names {
    pub(super) fn is_global(&self, token: u32) -> bool {
        self.owners[token as usize] == GLOBAL
    }
}

pub(super) struct Scopes<'a> {
    source: &'a str,
    tree: &'a Tree,
    names: Names,
    /// The variables that have each name, the innermost last.
    known: WordMap<'a, Vec<u32>>,
    /// The names in all open scopes, in the order in which they were declared.
    open: Vec<&'a str>,
}

impl<'a> Scopes<'a> {
    pub(super) fn read(source: &'a str, tree: &'a Tree) -> Names {
        let mut scopes = Self {
            source,
            tree,
            names: Names {
                owners: vec![NOTHING; tree.tokens.len()],
                ..Names::default()
            },
            known: WordMap::default(),
            open: Vec::new(),
        };
        scopes.node(tree.root());
        scopes.names
    }

    fn word(&self, token: u32) -> &'a str {
        let token = &self.tree.tokens[token as usize];
        &self.source[token.start as usize..token.end as usize]
    }

    fn first(&self, id: Id) -> u32 {
        self.tree.tokens_of(id).start
    }

    fn scope(&mut self, read: impl FnOnce(&mut Self)) {
        let start = self.open.len();
        read(self);
        for name in self.open.drain(start..) {
            if let Some(variables) = self.known.get_mut(name) {
                variables.pop();
            }
        }
    }

    fn declare(&mut self, token: u32, declared: Declared, statement: Id) {
        let name = self.word(token);
        let variable = self.names.variables.len() as u32;
        self.names.variables.push(Variable {
            token,
            declared,
            statement,
            is_read: false,
            is_set: false,
        });
        self.names.owners[token as usize] = variable;
        self.known.entry(name).or_default().push(variable);
        self.open.push(name);
    }

    fn find(&self, token: u32) -> Option<u32> {
        self.known.get(self.word(token))?.last().copied()
    }

    fn mention(&mut self, token: u32, is_set: bool) {
        if let Some(found) = self.find(token) {
            self.names.owners[token as usize] = found;
            if let Some(variable) = self.names.variables.get_mut(found as usize) {
                variable.is_read |= !is_set;
                variable.is_set |= is_set;
            }
        } else {
            self.names.owners[token as usize] = GLOBAL;
            self.names.globals.push(Global { token, is_set });
        }
    }

    fn all(&mut self, ids: &[Id]) {
        for &id in ids {
            self.node(id);
        }
    }

    fn node(&mut self, id: Id) {
        let tree = self.tree;
        let children = tree.children(id);
        match tree.kind(id) {
            Node::Block => self.scope(|scopes| scopes.all(children)),
            Node::Local => {
                self.all(&children[1..]);
                self.bindings(children[0], Declared::Local, id);
            }
            Node::Capture => {
                self.node(children[1]);
                self.binding(children[0], Declared::Local, id);
            }
            Node::LocalFunction => {
                let body = children.last().copied().unwrap_or(id);
                self.declare(self.first(body) - 1, Declared::Function, id);
                self.all(children);
            }
            Node::Function => self.function(children),
            Node::If => self.scope(|scopes| scopes.all(children)),
            Node::While => self.scope(|scopes| scopes.all(children)),
            Node::Repeat => self.scope(|scopes| {
                scopes.all(tree.children(children[0]));
                scopes.node(children[1]);
            }),
            Node::NumericFor => {
                self.node(children[1]);
                self.scope(|scopes| {
                    scopes.binding(children[0], Declared::Given, id);
                    scopes.node(children[2]);
                });
            }
            Node::GenericFor => {
                self.node(children[1]);
                self.scope(|scopes| {
                    scopes.bindings(children[0], Declared::Given, id);
                    scopes.node(children[2]);
                });
            }
            Node::Body => self.scope(|scopes| scopes.all(children)),
            Node::Parameter => {
                self.all(children);
                if tree.tokens[self.first(id) as usize].kind == Kind::Name {
                    self.declare(self.first(id), Declared::Given, id);
                }
            }
            Node::Assignment => {
                self.node(children[1]);
                for &target in tree.children(children[0]) {
                    self.target(target);
                }
            }
            Node::Update => {
                self.node(children[1]);
                self.target(children[0]);
            }
            Node::Name => self.mention(self.first(id), false),
            Node::TypeName => {
                let first = self.first(id);
                let is_member = tree.token_of(id, Kind::Period).is_some();
                if is_member && self.find(first).is_some() {
                    self.mention(first, false);
                }
                self.all(children);
            }
            _ => self.all(children),
        }
    }

    fn target(&mut self, id: Id) {
        if self.tree.is(id, Node::Name) {
            self.mention(self.first(id), true);
        } else {
            self.node(id);
        }
    }

    fn function(&mut self, children: &[Id]) {
        let (Some(&body), Some(&name)) = (children.last(), children.iter().rev().nth(1)) else {
            return;
        };
        self.all(&children[..children.len() - 2]);
        let tokens = self.tree.tokens_of(name);
        self.mention(tokens.start, tokens.len() == 1);
        let is_method = self.tree.token_of(name, Kind::Colon).is_some();
        self.scope(|scopes| {
            if is_method {
                scopes.declare_self();
            }
            scopes.node(body);
        });
    }

    fn declare_self(&mut self) {
        self.known.entry("self").or_default().push(NOTHING);
        self.open.push("self");
    }

    fn bindings(&mut self, list: Id, declared: Declared, statement: Id) {
        for &binding in self.tree.children(list) {
            self.binding(binding, declared, statement);
        }
    }

    fn binding(&mut self, binding: Id, declared: Declared, statement: Id) {
        self.all(self.tree.children(binding));
        self.declare(self.first(binding), declared, statement);
    }
}
