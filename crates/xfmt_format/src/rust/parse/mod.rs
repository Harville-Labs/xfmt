mod atom;
mod attribute;
mod block;
mod braces;
mod expression;
mod function;
mod generics;
mod import;
mod item;
mod macros;
mod operator;
mod pattern;
mod statement;
mod types;

use super::{
    token::{DROPPED, Kind, RAW, SPACE, TIGHT, Token},
    tree::{FLAT, IN_MACRO, Id, NONE, Node, Shape, Tree, token_width, width},
    widths::Limits,
};
use crate::Unformattable;

pub(super) type Parsed<T = Id> = Result<T, Unformattable>;

/// How deep code can nest before it is refused.
const MAX_DEPTH: usize = 160;
/// How many levels of nodes code can have before it is refused.
const MAX_HEIGHT: u16 = 500;
/// How many tokens may be read again, for each token in the file, while guessing what a macro
/// holds.
const RETRIES_PER_TOKEN: usize = 12;
const FREE_RETRIES: usize = 1000;

pub(super) struct Parser<'a> {
    pub(super) source: &'a [u8],
    pub(super) tokens: &'a mut [Token],
    pub(super) tree: &'a mut Tree,
    /// Nodes that wait for the node that will hold them.
    pub(super) waiting: &'a mut Vec<Id>,
    at: usize,
    space: bool,
    depth: usize,
    macro_depth: usize,
    retries: usize,
    allows_struct: bool,
    limits: Limits,
}

/// Where a node starts.
#[derive(Clone, Copy)]
struct Mark {
    first: u32,
    head: u32,
    waiting: usize,
}

/// What the one-line form does with a comma after the last item.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LastComma {
    Dropped,
    Kept,
    /// Kept after a lone item, where it makes a tuple.
    KeptAlone,
}

/// Enough to undo everything read since.
#[derive(Clone, Copy)]
struct Checkpoint {
    at: usize,
    space: bool,
    depth: usize,
    waiting: usize,
    sizes: (usize, usize),
    allows_struct: bool,
}

impl<'a> Parser<'a> {
    pub(super) fn new(
        source: &'a [u8],
        tokens: &'a mut [Token],
        tree: &'a mut Tree,
        waiting: &'a mut Vec<Id>,
        limits: Limits,
    ) -> Self {
        tree.clear();
        waiting.clear();
        let retries = tokens.len() * RETRIES_PER_TOKEN + FREE_RETRIES;
        Self {
            source,
            tokens,
            tree,
            waiting,
            at: 0,
            space: false,
            depth: 0,
            macro_depth: 0,
            retries,
            allows_struct: true,
            limits,
        }
    }

    pub(super) fn file(&mut self) -> Parsed {
        let mark = self.mark();
        self.inner_attributes()?;
        while self.kind() != Kind::End {
            self.space = false;
            let item = self.item()?;
            self.waiting.push(item);
        }
        let root = self.close(mark, Shape::File, 0, NONE);
        if self.tree.node(root).height > MAX_HEIGHT {
            self.at = 0;
            return self.problem("the code is nested too deeply");
        }
        Ok(root)
    }

    fn kind(&self) -> Kind {
        self.tokens[self.at].kind
    }

    fn peek(&self, ahead: usize) -> Kind {
        self.tokens
            .get(self.at + ahead)
            .map_or(Kind::End, |token| token.kind)
    }

    fn is(&self, kind: Kind) -> bool {
        self.kind() == kind
    }

    /// Whether the token `ahead` directly follows the one before it.
    fn is_joined(&self, ahead: usize) -> bool {
        self.tokens
            .get(self.at + ahead)
            .is_some_and(|token| token.has(TIGHT))
    }

    fn is_name_at(&self, ahead: usize, name: &[u8]) -> bool {
        self.tokens
            .get(self.at + ahead)
            .is_some_and(|token| token.kind == Kind::Name && token.text(self.source) == name)
    }

    fn is_name(&self, name: &[u8]) -> bool {
        self.is_name_at(0, name)
    }

    fn problem<T>(&self, reason: &'static str) -> Parsed<T> {
        Err(Unformattable {
            offset: self.tokens[self.at].start as usize,
            reason,
        })
    }

    /// Asks for a space before the next token.
    fn gap(&mut self) {
        self.space = true;
    }

    fn previous(&self) -> (u32, u32) {
        let last = self.at.checked_sub(1).map(|at| self.tokens[at]);
        last.map_or((0, 0), |token| (token.column, token.misplaced))
    }

    fn bump(&mut self) {
        let (column, misplaced) = self.previous();
        let space = std::mem::take(&mut self.space);
        let token = &mut self.tokens[self.at];
        token.flags &= !(SPACE | DROPPED | RAW);
        if space {
            token.flags |= SPACE;
        }
        token.misplaced = misplaced + u32::from(token.is_misplaced());
        let columns = token_width(self.source, *token) as u32 + u32::from(space);
        token.column = column.saturating_add(columns);
        self.at += 1;
    }

    /// Reads a token that the one-line form leaves out.
    fn bump_dropped(&mut self) {
        let (column, misplaced) = self.previous();
        let token = &mut self.tokens[self.at];
        token.flags = token.flags & !(SPACE | RAW) | DROPPED;
        token.column = column;
        token.misplaced = misplaced + 1;
        self.at += 1;
    }

    /// Reads a token whose distance from the one before it must not change.
    fn bump_raw(&mut self) {
        let (column, misplaced) = self.previous();
        let from = self.at.checked_sub(1).map_or(0, |at| self.tokens[at].end);
        self.space = false;
        let token = &mut self.tokens[self.at];
        token.flags = token.flags & !(SPACE | DROPPED) | RAW;
        token.misplaced = misplaced;
        let columns = token_width(self.source, *token) as u32 + (token.start - from);
        token.column = column.saturating_add(columns);
        self.at += 1;
    }

    fn eat(&mut self, kind: Kind) -> bool {
        let found = self.kind() == kind;
        if found {
            self.bump();
        }
        found
    }

    fn expect(&mut self, kind: Kind) -> Parsed<()> {
        if self.eat(kind) {
            Ok(())
        } else {
            self.unexpected()
        }
    }

    #[cold]
    fn unexpected<T>(&self) -> Parsed<T> {
        self.problem("this is not Rust that xfmt understands")
    }

    fn enter(&mut self) -> Parsed<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.problem("the code is nested too deeply");
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    fn mark(&self) -> Mark {
        let at = self.at as u32;
        Mark {
            first: at,
            head: at,
            waiting: self.waiting.len(),
        }
    }

    /// Starts a node at the first token of a node that has already been read.
    fn mark_at(&mut self, node: Id) -> Mark {
        let first = self.tree.node(node).first;
        let mark = Mark {
            first,
            head: first,
            waiting: self.waiting.len(),
        };
        self.waiting.push(node);
        mark
    }

    fn close(&mut self, mark: Mark, shape: Shape, flags: u8, op: u32) -> Id {
        let end = self.at as u32;
        let mut flags = flags;
        if flags & FLAT != 0 && end > mark.first {
            let last = self.tokens[end as usize - 1];
            if last.comments != self.tokens[mark.first as usize].comments || mark.head != mark.first
            {
                flags &= !FLAT;
            }
        }
        if self.macro_depth > 0 {
            flags |= IN_MACRO;
        }
        let node = Node {
            shape,
            flags,
            first: mark.first,
            head: mark.head,
            end,
            op,
            ..Node::default()
        };
        self.tree.add(node, self.waiting.drain(mark.waiting..))
    }

    /// A comma at the end of a list can matter to a macro.
    fn last_comma(&self, outside: LastComma) -> LastComma {
        if self.macro_depth > 0 {
            LastComma::Kept
        } else {
            outside
        }
    }

    fn width(&self, first: u32, end: u32) -> usize {
        width(self.source, self.tokens, first, end)
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            at: self.at,
            space: self.space,
            depth: self.depth,
            waiting: self.waiting.len(),
            sizes: self.tree.sizes(),
            allows_struct: self.allows_struct,
        }
    }

    fn restore(&mut self, checkpoint: Checkpoint) {
        self.retries = self.retries.saturating_sub(self.at - checkpoint.at);
        self.at = checkpoint.at;
        self.space = checkpoint.space;
        self.depth = checkpoint.depth;
        self.waiting.truncate(checkpoint.waiting);
        self.tree.truncate(checkpoint.sizes);
        self.allows_struct = checkpoint.allows_struct;
    }

    /// Reads `item, item, item` up to the closing token, which it leaves. Returns whether the
    /// list ends with a comma.
    fn list(
        &mut self,
        close: Kind,
        last: LastComma,
        mut item: impl FnMut(&mut Self) -> Parsed,
    ) -> Parsed<bool> {
        let mut count = 0;
        while !self.is(close) {
            let node = item(self)?;
            self.waiting.push(node);
            count += 1;
            if self.is(close) {
                return Ok(false);
            }
            if !self.is(Kind::Comma) {
                return self.unexpected();
            }
            if self.peek(1) == close {
                if last == LastComma::Kept || last == LastComma::KeptAlone && count == 1 {
                    self.bump();
                } else {
                    self.bump_dropped();
                }
                return Ok(true);
            }
            self.bump();
            self.gap();
        }
        Ok(false)
    }
}

fn flat_if(condition: bool) -> u8 {
    if condition { FLAT } else { 0 }
}
