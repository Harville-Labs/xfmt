use super::token::Kind;

pub(crate) const NONE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Name,
    Number,
    Constant,
    /// One or more adjacent string literals.
    String,
    /// Operands and `Operator` nodes in turn, with every precedence flattened together.
    Binary,
    Operator,
    Unary,
    Not,
    Conditional,
    Lambda,
    Call,
    Subscript,
    Attribute,
    /// A tuple with its own brackets, or none in `Bare`.
    Tuple,
    Bare,
    List,
    Set,
    Dict,
    Generator,
    /// `key: value`, `name=value`, or a comprehension clause's pieces.
    Item,
    Keyword,
    Parameter,
    Clause,
    Star,
    DoubleStar,
    Await,
    Yield,
    Walrus,
    Slice,
    Marker,
}

/// An expression. Children are linked through `next`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Node {
    pub(crate) shape: Shape,
    /// The operator's token kind, or the element kind of a comprehension.
    pub(crate) detail: Kind,
    /// First and last tokens, without any parentheses around the expression.
    pub(crate) first: u32,
    pub(crate) last: u32,
    pub(crate) child: u32,
    pub(crate) next: u32,
    /// The outermost redundant opening parenthesis, or `NONE`.
    pub(crate) paren: u32,
}

impl Node {
    pub(crate) fn is_parenthesized(&self) -> bool {
        self.paren != NONE
    }
}

#[derive(Debug, Default)]
pub(crate) struct Tree {
    pub(crate) nodes: Vec<Node>,
}

impl Tree {
    pub(crate) fn add(&mut self, shape: Shape, first: usize, last: usize) -> u32 {
        self.nodes.push(Node {
            shape,
            detail: Kind::End,
            first: first as u32,
            last: last as u32,
            child: NONE,
            next: NONE,
            paren: NONE,
        });
        self.nodes.len() as u32 - 1
    }

    pub(crate) fn get(&self, id: u32) -> Node {
        self.nodes[id as usize]
    }

    pub(crate) fn node(&mut self, id: u32) -> &mut Node {
        &mut self.nodes[id as usize]
    }

    pub(crate) fn children(&self, id: u32) -> Children<'_> {
        Children {
            tree: self,
            next: self.nodes[id as usize].child,
        }
    }
}

pub(crate) struct Children<'a> {
    tree: &'a Tree,
    next: u32,
}

impl Iterator for Children<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        if self.next == NONE {
            return None;
        }
        let id = self.next;
        self.next = self.tree.nodes[id as usize].next;
        Some(id)
    }
}

/// Links children in the order they are pushed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Links {
    pub(crate) first: u32,
    last: u32,
}

impl Links {
    pub(crate) fn new() -> Self {
        Self {
            first: NONE,
            last: NONE,
        }
    }

    pub(crate) fn push(&mut self, tree: &mut Tree, id: u32) {
        if self.last == NONE {
            self.first = id;
        } else {
            tree.node(self.last).next = id;
        }
        self.last = id;
    }
}
