mod declaration;
mod expression;
mod parameters;
mod statement;
mod types;

use super::{
    token::{Kind, Token},
    tree::{At, Id, List, Node, Tree},
};
use crate::Unformattable;

/// How deep code may nest. A link in a chain of calls takes one step.
const MAX_DEPTH: u32 = 1200;
/// How many steps a bracket, a block or an operator takes, which need more of the stack.
const NESTED: u32 = 4;

type Parsed<T> = Result<T, Unformattable>;

/// Buffers for the parts of a list while the rest of it is read.
#[derive(Default)]
pub(super) struct Scratch {
    nodes: Vec<Id>,
    parameters: Vec<parameters::Parameter>,
}

pub(super) struct Parser<'a> {
    pub(super) tokens: &'a [Token],
    pub(super) tree: &'a mut Tree,
    pub(super) scratch: &'a mut Scratch,
    at: usize,
    depth: u32,
    /// Whether this is the head of an `if`, `for` or `switch`, where `{` opens its body.
    in_header: bool,
}

pub(super) fn parse(tokens: &[Token], tree: &mut Tree, scratch: &mut Scratch) -> Parsed<()> {
    Parser::new(tokens, tree, scratch).file()
}

impl<'a> Parser<'a> {
    pub(super) fn new(tokens: &'a [Token], tree: &'a mut Tree, scratch: &'a mut Scratch) -> Self {
        tree.clear();
        scratch.nodes.clear();
        scratch.parameters.clear();
        Self {
            tokens,
            tree,
            scratch,
            at: 1,
            depth: 0,
            in_header: false,
        }
    }

    fn kind(&self) -> Kind {
        self.tokens[self.at].kind
    }

    fn here(&self) -> At {
        At::new(self.at)
    }

    fn kind_at(&self, at: At) -> Kind {
        self.tokens[at.index()].kind
    }

    /// Moves on, and returns the token that was here.
    fn next(&mut self) -> At {
        let at = self.here();
        if self.at + 1 < self.tokens.len() {
            self.at += 1;
        }
        at
    }

    fn accept(&mut self, kind: Kind) -> Option<At> {
        (self.kind() == kind).then(|| self.next())
    }

    fn expect(&mut self, kind: Kind, reason: &'static str) -> Parsed<At> {
        self.accept(kind).ok_or_else(|| self.fail(reason))
    }

    fn fail(&self, reason: &'static str) -> Unformattable {
        let offset = self.tokens[self.at].start as usize;
        Unformattable { offset, reason }
    }

    fn enter(&mut self) -> Parsed<()> {
        self.descend(NESTED)
    }

    fn leave(&mut self) {
        self.depth -= NESTED;
    }

    fn descend(&mut self, steps: u32) -> Parsed<()> {
        self.depth += steps;
        if self.depth > MAX_DEPTH {
            return Err(self.fail("the code is nested too deeply"));
        }
        Ok(())
    }

    /// Adds a node that ends at the token before this one.
    fn node(&mut self, first: At, node: Node) -> Id {
        self.tree.push(node, first, At::new(self.at - 1))
    }

    /// Reads parts for as long as `read` returns true. It adds them to `scratch.nodes`.
    fn collect(&mut self, mut read: impl FnMut(&mut Self) -> Parsed<bool>) -> Parsed<List> {
        let start = self.scratch.nodes.len();
        while read(self)? {}
        Ok(self.tree.list(self.scratch.nodes.drain(start..)))
    }

    /// Reads what `read` reads, which is in brackets, so that `{` is part of it.
    fn bracketed<T>(&mut self, read: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        let in_header = std::mem::replace(&mut self.in_header, false);
        let result = read(self);
        self.in_header = in_header;
        result
    }

    /// Reads the end of a statement, and returns whether a comment stands behind it.
    fn end_statement(&mut self) -> Parsed<bool> {
        match self.kind() {
            Kind::CloseParenthesis | Kind::CloseBrace => Ok(false),
            Kind::Semicolon => {
                self.next();
                Ok(self.tokens[self.at].is_remarked)
            }
            Kind::Newline => {
                let at = self.next();
                Ok(self.tokens[at.index()].is_remarked)
            }
            _ => Err(self.fail("a new line or `;` is missing here")),
        }
    }
}
