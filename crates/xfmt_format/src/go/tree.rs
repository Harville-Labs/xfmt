use std::num::NonZeroU32;

use super::token::{Kind, Token};

/// The index of a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct At(NonZeroU32);

/// The index of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Id(NonZeroU32);

impl At {
    pub(super) fn new(index: usize) -> Self {
        Self(NonZeroU32::new(index as u32).unwrap_or(NonZeroU32::MIN))
    }

    pub fn index(self) -> usize {
        self.0.get() as usize
    }
}

impl Id {
    pub fn index(self) -> usize {
        self.0.get() as usize
    }
}

/// A run of nodes in `Tree::lists`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct List {
    start: u32,
    length: u32,
}

impl List {
    pub fn is_empty(self) -> bool {
        self.length == 0
    }

    pub fn len(self) -> usize {
        self.length as usize
    }
}

/// What decides the spaces around the operators of an expression without its parentheses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mix {
    pub(super) has_sums: bool,
    pub(super) has_products: bool,
    /// The lowest precedence that needs spaces, because the operators would run together.
    pub(super) clash: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Node {
    Name,
    Literal,
    Binary {
        left: Id,
        operator: At,
        right: Id,
        mix: Mix,
    },
    Pair {
        key: Id,
        colon: At,
        value: Id,
    },
    /// `*x`, as a type or a value.
    Star(Id),
    /// An operator, which is the first token, before a value.
    Unary(Id),
    Function {
        signature: Id,
        body: Id,
    },
    Parentheses(Id),
    Selector {
        target: Id,
        name: At,
    },
    /// `x.(T)`, or `x.(type)` without a type.
    Assertion {
        target: Id,
        open: At,
        asserted: Option<Id>,
    },
    Index {
        target: Id,
        open: At,
        arguments: List,
    },
    Slice {
        target: Id,
        open: At,
        low: Option<Id>,
        high: Option<Id>,
        max: Option<Id>,
    },
    Call {
        function: Id,
        open: At,
        arguments: List,
        ellipsis: Option<At>,
    },
    Composite {
        of: Option<Id>,
        open: At,
        elements: List,
    },
    /// `...T`, or the `...` in `[...]T`.
    Ellipsis(Option<Id>),
    Array {
        length: Option<Id>,
        element: Id,
    },
    Struct {
        open: At,
        fields: List,
    },
    Interface {
        open: At,
        fields: List,
    },
    Signature {
        generics: Option<Id>,
        parameters: Id,
        results: Option<Id>,
    },
    /// Parameters or results. The first and last tokens are the brackets, if there are any.
    Parameters {
        fields: List,
        has_brackets: bool,
    },
    Map {
        key: Id,
        value: Id,
    },
    Channel {
        can_send: bool,
        can_receive: bool,
        arrow: Option<At>,
        value: Id,
    },
    Field {
        names: List,
        of: Id,
        tag: Option<At>,
        is_remarked: bool,
    },

    Declaration(Id),
    Empty {
        is_implicit: bool,
    },
    Labeled {
        colon: At,
        statement: Id,
    },
    Expression(Id),
    Send {
        channel: Id,
        arrow: At,
        value: Id,
    },
    /// `x++` or `x--`.
    Step {
        target: Id,
        operator: At,
    },
    Assign {
        left: List,
        operator: At,
        right: List,
    },
    Go(Id),
    Defer(Id),
    Return(List),
    Branch(Option<At>),
    Block(List),
    If {
        setup: Option<Id>,
        condition: Id,
        body: Id,
        otherwise: Option<Id>,
    },
    /// A branch of a `switch`. The first token is `case` or `default`.
    Case {
        values: List,
        colon: At,
        body: List,
    },
    /// A branch of a `select`.
    Communication {
        statement: Option<Id>,
        colon: At,
        body: List,
    },
    Switch {
        setup: Option<Id>,
        tag: Option<Id>,
        body: Id,
    },
    TypeSwitch {
        setup: Option<Id>,
        guard: Id,
        body: Id,
    },
    Select(Id),
    For {
        setup: Option<Id>,
        condition: Option<Id>,
        step: Option<Id>,
        body: Id,
    },
    Range {
        key: Option<Id>,
        value: Option<Id>,
        operator: Option<At>,
        subject: Id,
        body: Id,
    },

    /// `import`, `const`, `var` or `type`, which is the first token.
    Group {
        open: Option<At>,
        specs: List,
    },
    Import {
        name: Option<At>,
        path: At,
        is_remarked: bool,
        moved: Option<NonZeroU32>,
    },
    Values {
        names: List,
        of: Option<Id>,
        values: List,
        is_remarked: bool,
    },
    Type {
        generics: Option<Id>,
        assign: Option<At>,
        of: Id,
        is_remarked: bool,
    },
    Method {
        receiver: Option<Id>,
        name: At,
        signature: Id,
        body: Option<Id>,
    },
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Entry {
    pub(super) node: Node,
    pub(super) first: At,
    pub(super) last: At,
}

/// Where sorting put an import, as offsets.
#[derive(Debug, Clone, Copy)]
pub(super) struct Move {
    pub(super) start: u32,
    pub(super) end: u32,
}

/// The declarations, statements and expressions of a file.
#[derive(Default)]
pub struct Tree {
    pub(super) entries: Vec<Entry>,
    pub(super) lists: Vec<Id>,
    pub(super) moves: Vec<Move>,
    pub declarations: List,
}

impl Tree {
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.lists.clear();
        self.moves.clear();
        let start = At::new(1);
        self.push(Node::Name, start, start);
    }

    pub(super) fn push(&mut self, node: Node, first: At, last: At) -> Id {
        let id = Id(At::new(self.entries.len()).0);
        self.entries.push(Entry { node, first, last });
        id
    }

    pub(super) fn list(&mut self, nodes: impl Iterator<Item = Id>) -> List {
        let start = self.lists.len();
        self.lists.extend(nodes);
        List {
            start: start as u32,
            length: (self.lists.len() - start) as u32,
        }
    }

    pub fn node(&self, id: Id) -> Node {
        self.entries[id.index()].node
    }

    pub fn first(&self, id: Id) -> At {
        self.entries[id.index()].first
    }

    pub fn last(&self, id: Id) -> At {
        self.entries[id.index()].last
    }

    pub fn items(&self, list: List) -> &[Id] {
        &self.lists[list.start as usize..][..list.len()]
    }

    /// Takes away parentheses around a node.
    pub fn bare(&self, mut id: Id) -> Id {
        while let Node::Parentheses(inner) = self.node(id) {
            id = inner;
        }
        id
    }

    pub(super) fn moved(&self, index: NonZeroU32) -> Move {
        self.moves[index.get() as usize - 1]
    }

    /// Takes away parentheses around a value before a block, unless a composite literal in them
    /// needs them.
    pub(super) fn without_parentheses(&self, mut id: Id) -> Id {
        while let Node::Parentheses(inner) = self.node(id) {
            if self.has_bare_composite(inner) {
                break;
            }
            id = inner;
        }
        id
    }

    /// Whether a composite literal outside parentheses starts with the name of a type.
    fn has_bare_composite(&self, id: Id) -> bool {
        let mut waiting = vec![id];
        while let Some(id) = waiting.pop() {
            match self.node(id) {
                Node::Parentheses(_) => {}
                Node::Composite { of, .. } => {
                    let mut of = of;
                    while let Some(Node::Selector { target, .. }) = of.map(|of| self.node(of)) {
                        of = Some(target);
                    }
                    if of.is_some_and(|of| self.node(of) == Node::Name) {
                        return true;
                    }
                }
                _ => self.children(id, &mut waiting),
            }
        }
        false
    }

    /// Whether this can only be a type or a constraint, never a value.
    pub(super) fn is_type_element(&self, mut id: Id, tokens: &[Token]) -> bool {
        loop {
            id = match self.node(id) {
                Node::Array { .. }
                | Node::Struct { .. }
                | Node::Signature { .. }
                | Node::Interface { .. }
                | Node::Map { .. }
                | Node::Channel { .. } => return true,
                Node::Unary(_) => return tokens[self.first(id).index()].kind == Kind::Tilde,
                Node::Binary { left, right, .. } => {
                    if self.is_type_element(right, tokens) {
                        return true;
                    }
                    left
                }
                Node::Parentheses(inner) => inner,
                _ => return false,
            };
        }
    }
}
