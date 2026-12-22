use super::token::Kind as Operator;

pub(crate) const NONE: u32 = u32::MAX;

/// What a node is. The comments name its fields `a` to `e` in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    /// Identifiers, `this`, `null` and every other lone word.
    Name,
    Private,
    Number,
    String,
    Regex,
    /// parts: alternating `TemplateText` and expression or type
    Template,
    TemplateText,
    /// tag, type arguments, template
    Tagged,
    /// items
    Array,
    Hole,
    /// members
    Object,
    /// key, value
    Property,
    /// name, default
    Shorthand,
    /// value
    Spread,
    /// key, signature, body, unused, decorators
    Method,
    /// name, signature, body
    Function,
    /// signature, body
    ArrowFunction,
    /// type parameters, parameters, return type
    Signature,
    /// parameters
    Parameters,
    /// binding, type, default, unused, decorators
    Parameter,
    /// name, type parameters, heritage, body, decorators
    Class,
    /// superclass, its type arguments, implemented types
    Heritage,
    /// members
    ClassBody,
    /// key, type, value, unused, decorators
    Field,
    /// statements
    StaticBlock,
    /// expression
    Decorator,
    /// operand
    Unary,
    Update,
    /// left, right
    Binary,
    Assignment,
    /// test, consequent, alternate
    Conditional,
    /// items
    Sequence,
    /// expression, in parentheses that carry a JSDoc type
    Parenthesized,
    /// callee, type arguments, arguments
    Call,
    New,
    /// items
    Arguments,
    /// object, property
    Member,
    Index,
    /// operand
    NonNull,
    /// expression, type
    Cast,
    /// type, expression
    TypeAssertion,
    /// expression, type arguments
    Instantiation,
    /// operand
    Await,
    Yield,
    /// name, type arguments, attributes, children
    Element,
    JsxText,
    /// expression
    JsxExpression,
    /// name, value
    Attribute,

    /// name, type arguments
    TypeName,
    /// left, right
    Qualified,
    /// element
    ArrayType,
    /// object, index
    IndexedType,
    /// items
    Tuple,
    /// name, type
    TupleMember,
    /// type
    OptionalType,
    RestType,
    /// items
    Union,
    Intersection,
    /// signature
    FunctionType,
    /// check, extends, consequent, alternate
    ConditionalType,
    /// name, constraint
    Infer,
    /// type
    TypeOperator,
    /// name, type arguments
    TypeQuery,
    /// argument, attributes, qualifier, type arguments
    ImportType,
    /// members
    ObjectType,
    /// name, constraint, renamed, type
    MappedType,
    /// name, type
    Predicate,
    /// key, type
    PropertySignature,
    /// key, signature
    MethodSignature,
    /// signature
    CallSignature,
    /// name, key type, value type
    IndexSignature,
    /// items
    TypeParameters,
    /// name, constraint, default
    TypeParameter,
    /// items
    TypeArguments,

    /// expression
    ExpressionStatement,
    Directive,
    /// statements
    Block,
    Empty,
    /// test, consequent, alternate
    If,
    /// initializer, test, update, body
    For,
    /// target, object, body
    ForIn,
    ForOf,
    /// test, body
    While,
    /// body, test
    DoWhile,
    /// value
    Return,
    Throw,
    /// label
    Break,
    Continue,
    /// label, statement
    Labeled,
    /// subject, cases
    Switch,
    /// test, statements
    Case,
    /// block, handler, finalizer
    Try,
    /// binding, type, block
    Catch,
    Debugger,
    /// object, body
    With,
    /// declarators
    Variables,
    /// binding, type, value
    Declarator,
    /// default name, named or namespace, source, attributes
    Import,
    /// alias
    Namespace,
    /// items
    Specifiers,
    /// name, alias
    Specifier,
    /// named or namespace, source, attributes
    ExportFrom,
    /// declaration, unused, unused, unused, decorators
    Export,
    /// value, unused, unused, unused, decorators
    ExportDefault,
    /// value
    ExportAssignment,
    /// name
    ExportNamespace,
    /// name, target
    ImportEquals,
    /// name, type parameters, type
    TypeAlias,
    /// name, type parameters, extended types, members
    Interface,
    /// name, members
    Enum,
    /// key, value
    EnumMember,
    /// name, body
    Module,
}

pub(crate) mod flag {
    /// In parentheses in the source. It carries no meaning, so checks ignore it.
    pub(crate) const PARENTHESIZED: u32 = 1;
    pub(crate) const OPTIONAL: u32 = 1 << 1;
    pub(crate) const COMPUTED: u32 = 1 << 2;
    pub(crate) const ASYNC: u32 = 1 << 3;
    pub(crate) const GENERATOR: u32 = 1 << 4;
    pub(crate) const STATIC: u32 = 1 << 5;
    pub(crate) const READONLY: u32 = 1 << 6;
    pub(crate) const PUBLIC: u32 = 1 << 7;
    pub(crate) const PRIVATE: u32 = 1 << 8;
    pub(crate) const PROTECTED: u32 = 1 << 9;
    pub(crate) const ABSTRACT: u32 = 1 << 10;
    pub(crate) const OVERRIDE: u32 = 1 << 11;
    pub(crate) const DECLARE: u32 = 1 << 12;
    pub(crate) const ACCESSOR: u32 = 1 << 13;
    pub(crate) const GET: u32 = 1 << 14;
    pub(crate) const SET: u32 = 1 << 15;
    pub(crate) const DEFINITE: u32 = 1 << 16;
    /// A statement, where the same kind can also be an expression.
    pub(crate) const STATEMENT: u32 = 1 << 17;
    /// `export type`, `import type` and type-only specifiers.
    pub(crate) const TYPE: u32 = 1 << 18;
    pub(crate) const PREFIX: u32 = 1 << 19;
    pub(crate) const SELF_CLOSING: u32 = 1 << 20;
    /// An optional chain that parentheses cut off, which changes what a missing value skips.
    pub(crate) const CUT_CHAIN: u32 = 1 << 21;
    pub(crate) const CONST: u32 = 1 << 22;
    pub(crate) const IN: u32 = 1 << 23;
    pub(crate) const OUT: u32 = 1 << 24;
    pub(crate) const ASSERTS: u32 = 1 << 25;
    pub(crate) const NEW: u32 = 1 << 26;
    pub(crate) const REST: u32 = 1 << 27;
    pub(crate) const MINUS_READONLY: u32 = 1 << 28;
    pub(crate) const MINUS_OPTIONAL: u32 = 1 << 29;
    pub(crate) const PLUS: u32 = 1 << 30;
    /// A trailing comma, or a line break after an opening brace, that layout depends on.
    pub(crate) const OPENED: u32 = 1 << 31;
    pub(crate) const LAYOUT: u32 = PARENTHESIZED | OPENED;
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Node {
    pub(crate) kind: Kind,
    pub(crate) op: Operator,
    pub(crate) flags: u32,
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) next: u32,
    pub(crate) a: u32,
    pub(crate) b: u32,
    pub(crate) c: u32,
    pub(crate) d: u32,
    pub(crate) e: u32,
}

impl Node {
    pub(crate) const fn new(kind: Kind, start: u32, end: u32) -> Self {
        Self {
            kind,
            op: Operator::End,
            flags: 0,
            start,
            end,
            next: NONE,
            a: NONE,
            b: NONE,
            c: NONE,
            d: NONE,
            e: NONE,
        }
    }

    pub(crate) fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }
}

/// Collects children into a list linked through `next`.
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
        if id == NONE {
            return;
        }
        if self.last == NONE {
            self.first = id;
        } else {
            tree.node(self.last).next = id;
        }
        self.last = id;
    }
}

#[derive(Debug, Default)]
pub(crate) struct Tree {
    pub(crate) nodes: Vec<Node>,
}

impl Tree {
    pub(crate) fn add(&mut self, node: Node) -> u32 {
        self.nodes.push(node);
        self.nodes.len() as u32 - 1
    }

    #[inline]
    pub(crate) fn get(&self, id: u32) -> &Node {
        self.nodes.get(id as usize).unwrap_or(&NOTHING)
    }

    pub(crate) fn node(&mut self, id: u32) -> &mut Node {
        &mut self.nodes[id as usize]
    }

    pub(crate) fn kind(&self, id: u32) -> Option<Kind> {
        self.nodes.get(id as usize).map(|node| node.kind)
    }

    pub(crate) fn is(&self, id: u32, kind: Kind) -> bool {
        self.kind(id) == Some(kind)
    }

    pub(crate) fn list(&self, first: u32) -> List<'_> {
        List {
            tree: self,
            next: first,
        }
    }

    pub(crate) fn count(&self, first: u32) -> usize {
        self.list(first).count()
    }
}

#[derive(Clone)]
pub(crate) struct List<'a> {
    tree: &'a Tree,
    next: u32,
}

impl Iterator for List<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        let id = self.next;
        if id == NONE {
            return None;
        }
        self.next = self.tree.get(id).next;
        Some(id)
    }
}

/// What `Tree::get` finds for `NONE`.
static NOTHING: Node = Node::new(Kind::Hole, 0, 0);
