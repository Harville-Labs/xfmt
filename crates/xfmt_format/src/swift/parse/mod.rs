mod ahead;
mod attributes;
mod closures;
mod cursor;
mod declarations;
mod expressions;
mod fold;
mod functions;
mod look;
mod names;
mod operands;
mod patterns;
mod postfix;
mod statements;
mod types;

use std::ops::Deref;

use super::{
    lex::refuse,
    token::{Kind, Token},
    tree::{Child, Node, Tree},
};
use crate::Unformattable;
use cursor::{Cursor, find_partners};

/// How deep code may be nested, which keeps the stack within bounds.
const MAX_DEPTH: usize = 150;

type Parsed<T = ()> = Result<T, Unformattable>;

/// What comes around an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Flavor {
    Basic,
    /// Before the `{` of a statement, which isn't a closure.
    Condition,
    /// In the arguments of an attribute.
    Attribute,
    /// After `#if`, where a line break ends it.
    Directive,
}

#[derive(Default)]
pub struct Scratch {
    pub input: Vec<Token>,
    partners: Vec<u32>,
    stack: Vec<Child>,
}

/// Turns tokens into a tree, or refuses the file at the first thing it doesn't expect.
pub fn parse(source: &str, tree: &mut Tree, scratch: &mut Scratch) -> Parsed {
    tree.clear();
    find_partners(&scratch.input, &mut scratch.partners);
    scratch.stack.clear();
    let mut parser = Parser {
        at: Cursor::new(source, &scratch.input, &scratch.partners),
        tree,
        stack: &mut scratch.stack,
        depth: 0,
        pattern: Matching::None,
    };
    parser.file()
}

/// Whether names in an expression are patterns that match or bind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Matching {
    None,
    Match,
    Bind,
}

struct Parser<'a> {
    at: Cursor<'a>,
    tree: &'a mut Tree,
    stack: &'a mut Vec<Child>,
    depth: usize,
    pattern: Matching,
}

impl<'a> Deref for Parser<'a> {
    type Target = Cursor<'a>;

    fn deref(&self) -> &Self::Target {
        &self.at
    }
}

impl Parser<'_> {
    fn mark(&self) -> usize {
        self.stack.len()
    }

    /// Makes one node of everything read since the mark.
    fn finish(&mut self, kind: Node, mark: usize) {
        let node = self.tree.add(kind, &self.stack[mark..]);
        self.stack.truncate(mark);
        self.stack.push(node);
    }

    fn empty(&mut self, kind: Node) {
        self.finish(kind, self.mark());
    }

    fn unexpected<T>(&self) -> Parsed<T> {
        refuse(
            self.current.start as usize,
            "the parser doesn't expect this here",
        )
    }

    fn nested(&mut self, read: impl FnOnce(&mut Self) -> Parsed) -> Parsed {
        if self.depth == MAX_DEPTH {
            return refuse(self.current.start as usize, "it is nested too deeply");
        }
        self.depth += 1;
        read(self)?;
        self.depth -= 1;
        Ok(())
    }

    fn matching(&mut self, pattern: Matching, read: impl FnOnce(&mut Self) -> Parsed) -> Parsed {
        let outer = std::mem::replace(&mut self.pattern, pattern);
        read(self)?;
        self.pattern = outer;
        Ok(())
    }

    fn push(&mut self, token: Token) {
        let index = self.tree.tokens.len() as u32;
        self.tree.tokens.push(token);
        self.stack.push(Child::token(index));
    }

    fn eat(&mut self) {
        self.push(self.current);
        self.at.advance();
    }

    fn eat_as(&mut self, kind: Kind) {
        self.push(Token {
            kind,
            ..self.current
        });
        self.at.advance();
    }

    /// Takes the first bytes of the current token as a token of its own.
    fn eat_prefix(&mut self, length: u32, kind: Kind) {
        self.push(Token {
            end: self.current.start + length,
            kind,
            ..self.current
        });
        self.at.advance_prefix(length);
    }

    fn take(&mut self, kind: Kind) -> bool {
        let is = self.is(kind);
        if is {
            self.eat();
        }
        is
    }

    fn expect(&mut self, kind: Kind) -> Parsed {
        if self.take(kind) {
            Ok(())
        } else {
            self.unexpected()
        }
    }

    fn take_word(&mut self, word: &str) -> bool {
        let is = self.is_word(word);
        if is {
            self.eat();
        }
        is
    }

    fn expect_word(&mut self, word: &str) -> Parsed {
        if self.take_word(word) {
            Ok(())
        } else {
            self.unexpected()
        }
    }

    fn take_operator(&mut self, text: &str) -> bool {
        let is = self.is_operator(text);
        if is {
            self.eat();
        }
        is
    }

    fn take_ellipsis(&mut self) -> bool {
        let is = self.has_prefix("...");
        if is {
            self.eat_prefix(3, Kind::PostfixOperator);
        }
        is
    }

    fn expect_angle(&mut self, angle: &str) -> Parsed {
        if self.has_prefix(angle) {
            self.eat_prefix(1, Kind::BinaryOperator);
            Ok(())
        } else {
            self.unexpected()
        }
    }

    fn is_top(&self, kind: Node) -> bool {
        self.stack
            .last()
            .and_then(|child| child.as_node())
            .is_some_and(|node| self.tree.is(node, kind))
    }
}
