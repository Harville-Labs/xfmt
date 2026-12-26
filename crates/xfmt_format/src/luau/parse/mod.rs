mod expression;
mod function;
mod statement;
mod types;

use super::{
    Dialect,
    token::Kind,
    tree::{Id, Node, Tree},
};
use crate::Unformattable;

const DEEPEST: u32 = 180;

pub(super) type Parsed<T = ()> = Result<T, Unformattable>;

struct Parser<'a> {
    source: &'a [u8],
    tree: &'a mut Tree,
    dialect: Dialect,
    at: u32,
    depth: u32,
    /// The nodes whose parent isn't known yet.
    waiting: Vec<Id>,
}

/// Where a node starts, and how many nodes were waiting there.
#[derive(Clone, Copy)]
struct Mark {
    token: u32,
    waiting: usize,
}

/// Reads the tokens of a tree into nodes.
pub(super) fn parse(source: &[u8], dialect: Dialect, tree: &mut Tree) -> Parsed {
    tree.clear();
    let mut parser = Parser {
        source,
        tree,
        dialect,
        at: 0,
        depth: 0,
        waiting: Vec::new(),
    };
    parser.block()?;
    parser.expect(Kind::Eof, "this doesn't belong to any block")
}

impl Parser<'_> {
    fn peek(&self) -> Kind {
        self.peek_at(0)
    }

    fn peek_at(&self, distance: u32) -> Kind {
        let token = self.tree.tokens.get((self.at + distance) as usize);
        token.map_or(Kind::Eof, |token| token.kind)
    }

    /// Whether a token starts right where the one before it ends.
    fn is_joined(&self, distance: u32) -> bool {
        let at = (self.at + distance) as usize;
        let tokens = &self.tree.tokens;
        tokens
            .get(at)
            .is_some_and(|token| token.start == tokens[at - 1].end)
    }

    fn word_at(&self, distance: u32) -> &[u8] {
        let token = self.tree.tokens.get((self.at + distance) as usize);
        token.map_or(b"", |token| token.text(self.source))
    }

    fn advance(&mut self) {
        self.at += 1;
    }

    fn take(&mut self, kind: Kind) -> bool {
        let is_there = self.peek() == kind;
        self.at += u32::from(is_there);
        is_there
    }

    fn expect(&mut self, kind: Kind, reason: &'static str) -> Parsed {
        if self.take(kind) {
            Ok(())
        } else {
            self.error(reason)
        }
    }

    fn error<T>(&self, reason: &'static str) -> Parsed<T> {
        let last = self.tree.tokens.len() - 1;
        let token = self.tree.tokens[(self.at as usize).min(last)];
        Err(Unformattable {
            offset: token.start as usize,
            reason,
        })
    }

    fn mark(&self) -> Mark {
        Mark {
            token: self.at,
            waiting: self.waiting.len(),
        }
    }

    /// Ends a node with everything that was read since the mark.
    fn finish(&mut self, mark: Mark, kind: Node) {
        let children = &self.waiting[mark.waiting..];
        let id = self.tree.add(kind, mark.token..self.at, children);
        self.waiting.truncate(mark.waiting);
        self.waiting.push(id);
    }

    fn last_kind(&self) -> Option<Node> {
        self.waiting.last().map(|&id| self.tree.kind(id))
    }

    fn nested(&mut self, read: impl FnOnce(&mut Self) -> Parsed) -> Parsed {
        if self.depth == DEEPEST {
            return self.error("this code is nested too deeply");
        }
        self.depth += 1;
        read(self)?;
        self.depth -= 1;
        Ok(())
    }

    fn name(&mut self) -> Parsed {
        self.expect(Kind::Name, "a name should stand here")
    }
}
