//! Questions about what a node is, which decide how it may be laid out.

use super::{
    token::Kind,
    tree::{EXTRA, Id, NONE, Node, Shape},
    writer::Writer,
};

impl Writer<'_> {
    /// Returns what is under one `&`, `*`, `-`, `!`, `?` or `as`.
    pub(super) fn peel(&self, id: Id) -> Option<Id> {
        self.tree.peel(self.tokens, id)
    }

    pub(super) fn peeled(&self, id: Id) -> Id {
        self.tree.peeled(self.tokens, id)
    }

    pub(super) fn has_attributes(&self, id: Id) -> bool {
        let node = self.tree_node(id);
        node.first != node.head
    }

    /// Whether the last of `count` arguments may start on the line of the call and go on below.
    pub(super) fn can_overflow(&self, id: Id, count: usize) -> bool {
        let id = if self.has_attributes(id) {
            return false;
        } else {
            self.peeled(id)
        };
        match self.tree_node(id).shape {
            _ if self.has_attributes(id) => false,
            Shape::Block | Shape::Closure => true,
            Shape::Match
            | Shape::If
            | Shape::For
            | Shape::Loop
            | Shape::While
            | Shape::Array
            | Shape::StructLiteral
            | Shape::Call
            | Shape::Macro
            | Shape::Tuple => count == 1,
            Shape::Chain => count == 1 && self.ends_in_method(id),
            _ => false,
        }
    }

    fn ends_in_method(&self, chain: Id) -> bool {
        let last = self.kids(chain).last();
        last.is_some_and(|&last| self.tree_node(last).shape == Shape::Method)
    }

    pub(super) fn is_method_call(&self, id: Id) -> bool {
        let id = self.peeled(id);
        self.tree_node(id).shape == Shape::Chain && self.ends_in_method(id)
    }

    pub(super) fn is_nested_call(&self, id: Id) -> bool {
        self.tree.is_nested_call(self.tokens, id)
    }

    /// Whether the expression is a literal or a name, with little around it.
    pub(super) fn is_simple(&self, id: Id) -> bool {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        match node.shape {
            Shape::Literal => true,
            Shape::Leaf => self.token(node.head).kind.is_keyword(),
            Shape::Path => node.end - node.first == 1,
            Shape::Prefix | Shape::Cast => self.peel(id).is_some_and(|inner| self.is_simple(inner)),
            Shape::Chain => {
                self.is_simple(kids[0])
                    && kids[1..]
                        .iter()
                        .all(|&item| self.tree_node(item).shape == Shape::Field)
            }
            Shape::Index | Shape::Repeat => self.is_simple(kids[0]) && self.is_simple(kids[1]),
            _ => false,
        }
    }

    pub(super) fn is_every_simple(&self, items: &[Id]) -> bool {
        items.iter().all(|&item| self.is_simple(item))
    }

    /// Whether the node is a block without `unsafe`, `async` or a label before it.
    pub(super) fn is_plain_block(&self, node: Node) -> bool {
        node.shape == Shape::Block && node.op == node.head
    }

    pub(super) fn is_unsafe_block(&self, node: Node) -> bool {
        node.shape == Shape::Block
            && matches!(self.token(node.head).kind, Kind::Unsafe | Kind::Const)
    }

    pub(super) fn is_empty_block(&self, id: Id) -> bool {
        let node = self.tree_node(id);
        node.shape == Shape::Block
            && self.kids(id).is_empty()
            && !self.has_comments(node.op, node.end - 1)
    }

    /// Returns the expression of a block that holds one expression and nothing else.
    pub(super) fn lone_expression(&self, id: Id) -> Option<Id> {
        let node = self.tree_node(id);
        let &[statement] = self.kids(id) else {
            return None;
        };
        if node.shape != Shape::Block {
            return None;
        }
        let inner = self.tree_node(statement);
        let value = self.tree_node(*self.kids(statement).first()?);
        let is_statement =
            value.shape == Shape::Macro && self.token(value.op).kind == Kind::OpenBrace;
        let is_expression =
            inner.shape == Shape::ExpressionStatement && inner.op == NONE && !is_statement;
        let close = node.end - 1;
        let has_comments = !self.comments_before(inner.first).is_empty()
            || !self.comments_before(close).is_empty()
            || self.comments_within(inner.first, inner.end) > 0;
        let is_lone = is_expression && inner.first == inner.head && !has_comments;
        is_lone.then(|| self.kids(statement)[0])
    }

    /// Whether the expression ends the statement it starts, so nothing can be joined to it.
    pub(super) fn ends_statement(&self, id: Id) -> bool {
        matches!(
            self.tree_node(id).shape,
            Shape::If | Shape::Match | Shape::Block | Shape::While | Shape::Loop | Shape::For
        )
    }

    /// Returns the expression that the text of this one starts with.
    pub(super) fn leftmost(&self, id: Id) -> Id {
        let mut id = id;
        loop {
            let node = self.tree_node(id);
            let starts_with_kid = match node.shape {
                Shape::Call
                | Shape::Chain
                | Shape::Index
                | Shape::Binary
                | Shape::Assign
                | Shape::Cast => true,
                Shape::Range => node.has(EXTRA),
                _ => false,
            };
            if !starts_with_kid {
                return id;
            }
            id = self.kids(id)[0];
        }
    }

    /// Whether the last line of what the expression became can take more code after it.
    pub(super) fn is_block_like(&self, id: Id, from: usize) -> bool {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        match node.shape {
            Shape::Macro
            | Shape::Call
            | Shape::Array
            | Shape::Repeat
            | Shape::StructLiteral
            | Shape::While
            | Shape::If
            | Shape::Block
            | Shape::Loop
            | Shape::For
            | Shape::Match => self.is_multiline(from),
            Shape::Chain if kids.len() > 1 => self.ends_in_method(id) && self.is_multiline(from),
            Shape::Paren | Shape::Chain | Shape::Closure | Shape::Binary => {
                self.is_block_like(kids[kids.len() - 1], from)
            }
            Shape::Prefix if !self.token(node.head).kind.is_word() => {
                self.token(node.head).kind != Kind::And && self.is_block_like(kids[0], from)
            }
            Shape::Index => self.is_block_like(kids[1], from),
            Shape::Literal => self.is_multiline(from) && self.trimmed_last_width(from) <= 4,
            _ => false,
        }
    }
}
