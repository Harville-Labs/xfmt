use super::token::{Token, WIDE};
use xfmt_layout::display_width;

pub(super) type Id = u32;

pub(super) const NONE: u32 = u32::MAX;

/// What a node is, and which nodes it holds, in the order they are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    /// Tokens kept as they are written.
    Verbatim,
    Literal,
    /// A word such as `continue` with nothing below it.
    Leaf,
    /// Every generic argument list and qualified type in the path.
    Path,
    Paren,
    Tuple,
    Array,
    Repeat,
    /// What is called, then its arguments. `op` is the open parenthesis.
    Call,
    /// The first expression, then each `Method`, `Field` or `Await` after it.
    Chain,
    /// A list of generic arguments if there is one, then the arguments. `op` is the open
    /// parenthesis.
    Method,
    Field,
    Await,
    Index,
    /// A prefix of any length before one expression.
    Prefix,
    /// Every operand of a run of one operator.
    Binary,
    Assign,
    Cast,
    /// Up to two ends. `op` is the operator.
    Range,
    /// The path, then `FieldInit` and `Base`.
    StructLiteral,
    /// The value. `op` is the colon, or `NONE` for a shorthand.
    FieldInit,
    Base,
    /// Optional `InnerAttributes`, then statements. `op` is the open brace.
    Block,
    InnerAttributes,
    /// Condition and block pairs, then the last block when there is a plain `else`.
    If,
    While,
    For,
    Loop,
    /// The value, optional `InnerAttributes`, then every `Arm`. `op` is the open brace.
    Match,
    /// The pattern, a guard when `EXTRA` is set, then the body. `op` is the arrow.
    Arm,
    /// Every `Parameter`, a type when `EXTRA` is set, then the body. `op` is the last `|`.
    Closure,
    /// The pattern, a type when `EXTRA` is set, then the rest of a `let` condition.
    Let,
    /// The arguments. `op` is the open delimiter.
    Macro,
    MacroRules,
    /// A pattern, then a type unless it stands alone. `op` is the colon.
    Parameter,

    PatternName,
    PatternTupleStruct,
    PatternStruct,
    PatternField,
    PatternOr,

    /// The arguments between `<` and `>`.
    Generics,
    /// The inputs of `Fn(A) -> B`, then the output when `EXTRA` is set.
    FunctionArguments,
    /// `Name<..> = Type` or `Name: Bounds` inside generic arguments.
    Binding,
    /// A pointer to a function: an optional `Generics` binder, then `FunctionArguments`.
    FunctionPointer,
    Slice,
    /// Bounds joined by `+`.
    Bounds,
    /// One bound: an optional `Generics` binder, then the path.
    Bound,
    /// `T: Bounds = Default` where generics are declared. `op` is the `=`.
    GenericParameter,

    /// The pattern, then a type, a value and an `else` block, for each that is there.
    LetStatement,
    /// `op` is the semicolon, or `NONE`.
    ExpressionStatement,
    Empty,

    /// `op` is the name. Optional `Generics`, `Parameters`, an optional output, an optional
    /// `Where`, and an optional body.
    Function,
    Parameters,
    /// `op` is the name. Optional `Generics` and `Where`, then the fields.
    Struct,
    TupleStruct,
    FieldDefinition,
    Enum,
    /// Fields for a braced or tuple variant, then the value when `EXTRA` is set. `op` is the name.
    Variant,
    TupleVariant,
    Where,
    WherePredicate,
    Trait,
    TraitAlias,
    Impl,
    Module,
    Import,
    ExternCrate,
    Static,
    TypeAlias,
    ForeignModule,
    File,
}

/// The node can be written on one line.
pub(super) const FLAT: u8 = 1;
/// The node holds its optional part. `Shape` says which.
pub(super) const EXTRA: u8 = 2;
/// The list ends with a comma.
pub(super) const TRAILING: u8 = 4;
/// What a macro holds was read as code.
pub(super) const PARSED: u8 = 8;
/// A macro holds a value and a count, or a method has generic arguments.
pub(super) const SPLIT: u8 = 16;
/// The node is inside a macro call.
pub(super) const IN_MACRO: u8 = 32;
/// The braces around the body of a closure or an arm are left out on one line.
pub(super) const UNBRACED: u8 = 64;

#[derive(Debug, Clone, Copy)]
pub(super) struct Node {
    pub(super) shape: Shape,
    pub(super) flags: u8,
    pub(super) height: u16,
    /// The first token, which starts the attributes if there are any.
    pub(super) first: u32,
    /// The first token after the attributes.
    pub(super) head: u32,
    /// The token after the last one.
    pub(super) end: u32,
    pub(super) op: u32,
    pub(super) kids: u32,
    pub(super) count: u32,
}

impl Node {
    pub(super) fn has(self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}

#[derive(Debug, Default)]
pub(super) struct Tree {
    pub(super) nodes: Vec<Node>,
    kids: Vec<Id>,
}

impl Tree {
    pub(super) fn clear(&mut self) {
        self.nodes.clear();
        self.kids.clear();
    }

    pub(super) fn sizes(&self) -> (usize, usize) {
        (self.nodes.len(), self.kids.len())
    }

    pub(super) fn truncate(&mut self, sizes: (usize, usize)) {
        self.nodes.truncate(sizes.0);
        self.kids.truncate(sizes.1);
    }

    pub(super) fn node(&self, id: Id) -> Node {
        self.nodes[id as usize]
    }

    pub(super) fn kids(&self, id: Id) -> &[Id] {
        self.kids_of(self.nodes[id as usize])
    }

    pub(super) fn kids_of(&self, node: Node) -> &[Id] {
        &self.kids[node.kids as usize..(node.kids + node.count) as usize]
    }

    /// Returns what is under one `&`, `*`, `-`, `!`, `?` or `as`.
    pub(super) fn peel(&self, tokens: &[Token], id: Id) -> Option<Id> {
        let node = self.node(id);
        let is_wrapper = match node.shape {
            Shape::Prefix => !tokens[node.head as usize].kind.is_word(),
            Shape::Chain => node.count == 1,
            Shape::Cast => true,
            _ => false,
        };
        is_wrapper.then(|| self.kids(id)[0])
    }

    pub(super) fn peeled(&self, tokens: &[Token], id: Id) -> Id {
        let mut id = id;
        while let Some(inner) = self.peel(tokens, id) {
            id = inner;
        }
        id
    }

    /// Whether the node is a call of a function or macro.
    pub(super) fn is_nested_call(&self, tokens: &[Token], id: Id) -> bool {
        let inner = self.peeled(tokens, id);
        matches!(self.node(inner).shape, Shape::Call | Shape::Macro)
    }

    /// Adds a node that holds `kids`. Its height counts the levels below it.
    pub(super) fn add(&mut self, mut node: Node, kids: impl Iterator<Item = Id>) -> Id {
        node.kids = self.kids.len() as u32;
        self.kids.extend(kids);
        node.count = self.kids.len() as u32 - node.kids;
        for at in node.kids as usize..self.kids.len() {
            let kid = self.nodes[self.kids[at] as usize];
            node.height = node.height.max(kid.height.saturating_add(1));
            if !kid.has(FLAT) {
                node.flags &= !FLAT;
            }
        }
        self.nodes.push(node);
        self.nodes.len() as u32 - 1
    }
}

impl Default for Node {
    fn default() -> Self {
        Self {
            shape: Shape::Verbatim,
            flags: 0,
            height: 0,
            first: 0,
            head: 0,
            end: 0,
            op: NONE,
            kids: 0,
            count: 0,
        }
    }
}

/// The columns that the tokens from `first` up to `end` take on one line.
pub(super) fn width(source: &[u8], tokens: &[Token], first: u32, end: u32) -> usize {
    if first >= end {
        return 0;
    }
    let token = tokens[first as usize];
    let own = token_width(source, token);
    (tokens[end as usize - 1].column - token.column) as usize + own
}

pub(super) fn token_width(source: &[u8], token: Token) -> usize {
    if token.has(super::token::DROPPED) {
        0
    } else if token.has(WIDE) {
        display_width(token.text(source))
    } else {
        (token.end - token.start) as usize
    }
}
