use std::ops::Range;

use super::token::{Comment, Kind, Token};

pub type Id = u32;

/// What a node is. The comments name its children in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Node {
    /// statements
    Block,
    /// bindings, values
    Local,
    /// attributes, body
    LocalFunction,
    /// attributes, name, body
    Function,
    /// clauses
    If,
    /// condition, block
    IfClause,
    /// block
    ElseClause,
    /// condition, block
    While,
    /// block, condition
    Repeat,
    /// block
    Do,
    /// binding, values, block
    NumericFor,
    /// bindings, values, block
    GenericFor,
    /// values
    Return,
    Break,
    Continue,
    Goto,
    Label,
    /// targets, values
    Assignment,
    /// target, value
    Update,
    /// expression
    CallStatement,
    /// type parameters, type
    TypeAlias,
    /// body
    TypeFunction,

    /// bindings
    Bindings,
    /// type
    Binding,
    /// expressions
    Values,
    FunctionName,
    /// arguments
    Attribute,
    /// type parameters, parameters, type, block
    Body,
    /// parameters
    Parameters,
    /// type
    Parameter,
    /// type
    ReturnType,
    /// binding, value: the `local x = f()` of an `if` or `while`
    Capture,

    Name,
    Literal,
    Vararg,
    /// expressions
    Template,
    /// attributes, body
    Closure,
    /// fields
    Table,
    /// expression
    Item,
    /// expression
    NamedField,
    /// key, value
    KeyedField,
    /// operands of operators with the same precedence
    Binary,
    /// operand
    Unary,
    /// expression
    Parenthesized,
    /// condition and value in turn, and the last value
    IfExpression,
    /// expression, type
    Cast,
    /// what it starts from, then `Member`, `Index`, `Call`, `Method` or `Instantiation`
    Chain,
    Member,
    /// expression
    Index,
    /// arguments
    Call,
    /// type arguments, arguments
    Method,
    /// type arguments
    Instantiation,
    /// expressions
    Arguments,

    /// type parameters
    Generics,
    /// default
    Generic,
    /// type arguments
    TypeName,
    /// types
    TypeArguments,
    TypeLiteral,
    /// expression
    Typeof,
    /// properties
    TypeTable,
    /// type, after `read` or `write`
    TypeItem,
    /// type
    TypeProperty,
    /// key, type
    TypeIndexer,
    /// type parameters, parameters, result
    FunctionType,
    /// types and named types
    TypeParameters,
    /// type
    NamedType,
    /// types
    TypePack,
    /// type
    TypeParenthesized,
    /// type, unless it is written as `T...`
    Variadic,
    /// type
    Optional,
    /// types
    Union,
    /// types
    Intersection,
}

#[derive(Debug, Clone, Copy)]
struct Record {
    kind: Node,
    parent: Id,
    first: u32,
    end: u32,
    children: u32,
    children_end: u32,
}

/// A token or a node right below another node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Token(u32),
    Node(Id),
}

/// The syntax of a file. The last node is the block of the file. A child always comes before its
/// parent.
#[derive(Debug, Default)]
pub struct Tree {
    pub tokens: Vec<Token>,
    pub comments: Vec<Comment>,
    records: Vec<Record>,
    children: Vec<Id>,
}

impl Tree {
    pub(super) fn clear(&mut self) {
        self.records.clear();
        self.children.clear();
    }

    pub fn count(&self) -> usize {
        self.records.len()
    }

    pub fn root(&self) -> Id {
        self.records.len() as Id - 1
    }

    /// Adds a node for the tokens in a range.
    pub(super) fn add(&mut self, kind: Node, tokens: Range<u32>, children: &[Id]) -> Id {
        let id = self.records.len() as Id;
        let start = self.children.len() as u32;
        self.children.extend_from_slice(children);
        for &child in children {
            self.records[child as usize].parent = id;
        }
        self.records.push(Record {
            kind,
            parent: id,
            first: tokens.start,
            end: tokens.end,
            children: start,
            children_end: self.children.len() as u32,
        });
        id
    }

    pub fn kind(&self, id: Id) -> Node {
        self.records[id as usize].kind
    }

    pub fn is(&self, id: Id, kind: Node) -> bool {
        self.kind(id) == kind
    }

    pub fn parent(&self, id: Id) -> Option<Id> {
        let parent = self.records[id as usize].parent;
        (parent != id).then_some(parent)
    }

    pub fn children(&self, id: Id) -> &[Id] {
        let record = &self.records[id as usize];
        &self.children[record.children as usize..record.children_end as usize]
    }

    pub fn child(&self, id: Id, kind: Node) -> Option<Id> {
        let children = self.children(id).iter().copied();
        children.into_iter().find(|&child| self.is(child, kind))
    }

    /// The indexes of the tokens in a node. A block can have none.
    pub fn tokens_of(&self, id: Id) -> Range<u32> {
        let record = &self.records[id as usize];
        record.first..record.end
    }

    pub fn first(&self, id: Id) -> Token {
        self.tokens[self.records[id as usize].first as usize]
    }

    pub fn last(&self, id: Id) -> Token {
        let tokens = self.tokens_of(id);
        self.tokens[tokens.end.max(tokens.start + 1) as usize - 1]
    }

    pub fn is_empty(&self, id: Id) -> bool {
        self.tokens_of(id).is_empty()
    }

    /// The tokens and nodes right below a node, in order.
    pub fn parts(&self, id: Id) -> impl Iterator<Item = Part> + '_ {
        let tokens = self.tokens_of(id);
        let mut at = tokens.start;
        let mut children = self.children(id).iter().copied().peekable();
        std::iter::from_fn(move || {
            if let Some(child) = children.next_if(|&child| self.tokens_of(child).start <= at) {
                at = self.tokens_of(child).end;
                return Some(Part::Node(child));
            }
            let token = (at < tokens.end).then_some(Part::Token(at));
            at += 1;
            token
        })
    }

    /// The tokens right below a node.
    pub fn direct_tokens(&self, id: Id) -> impl Iterator<Item = u32> + '_ {
        self.parts(id).filter_map(|part| match part {
            Part::Token(token) => Some(token),
            Part::Node(_) => None,
        })
    }

    pub fn token_of(&self, id: Id, kind: Kind) -> Option<u32> {
        self.direct_tokens(id)
            .find(|&token| self.tokens[token as usize].kind == kind)
    }

    /// Whether a result has parentheses around a single type that reads the same without them.
    pub(super) fn has_loose_parentheses(&self, id: Id) -> bool {
        self.is(id, Node::TypeParenthesized)
            && matches!(
                self.kind(self.children(id)[0]),
                Node::TypeName
                    | Node::TypeLiteral
                    | Node::TypeTable
                    | Node::Typeof
                    | Node::Optional
            )
    }

    /// The expression inside any number of parentheses.
    pub fn without_parentheses(&self, id: Id) -> Id {
        let mut inner = id;
        while self.is(inner, Node::Parenthesized) {
            inner = self.children(inner)[0];
        }
        inner
    }
}
