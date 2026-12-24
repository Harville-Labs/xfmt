use super::token::{Kind, Token};

/// Stands for no token, as in a list that holds nothing.
pub const NONE: u32 = u32::MAX;

pub type Id = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Node {
    File,
    CodeBlockItemList,
    CodeBlockItem,
    MemberList,
    MemberItem,
    CodeBlock,
    MemberBlock,
    AccessorBlock,
    AccessorList,
    Accessor,
    AccessorParameters,

    AttributeList,
    Attribute,
    ModifierList,
    Modifier,
    AvailabilityList,
    AvailabilityArgument,
    AvailabilityLabeled,
    PlatformVersion,
    PlatformVersionList,
    PlatformVersionItem,
    BackDeployed,
    OriginallyDefinedIn,
    SelectorPieceList,
    SelectorPiece,
    OtherArguments,

    TypeDecl,
    MacroDecl,
    FunctionDecl,
    InitDecl,
    DeinitDecl,
    SubscriptDecl,
    VariableDecl,
    PatternBindingList,
    PatternBinding,
    EnumCaseDecl,
    EnumCaseElementList,
    EnumCaseElement,
    ImportDecl,
    TypeAliasDecl,
    AssociatedTypeDecl,
    OperatorDecl,
    OperatorPrecedence,
    PrecedenceGroupDecl,
    PrecedenceGroupList,
    PrecedenceGroupItem,
    PrecedenceGroupName,
    MacroExpansionDecl,
    IfConfigDecl,
    IfConfigClause,
    SourceLocation,
    UsingDecl,

    Signature,
    ParameterClause,
    ParameterList,
    Parameter,
    EnumParameterClause,
    EnumParameterList,
    EffectSpecifiers,
    ThrowsClause,
    ReturnClause,
    InitializerClause,
    TypeInitializerClause,
    TypeAnnotation,
    InheritanceClause,
    InheritedTypeList,
    InheritedType,
    GenericParameterClause,
    GenericParameterList,
    GenericParameter,
    PrimaryAssociatedTypeClause,
    WhereClause,
    RequirementList,
    Requirement,
    SameTypeRequirement,
    ConformanceRequirement,

    ExpressionStmt,
    LabeledStmt,
    GuardStmt,
    ForStmt,
    WhileStmt,
    RepeatStmt,
    DoStmt,
    CatchClause,
    CatchItem,
    DeferStmt,
    BreakStmt,
    ContinueStmt,
    FallthroughStmt,
    ReturnStmt,
    ThrowStmt,
    YieldStmt,
    DiscardStmt,
    ConditionList,
    Condition,
    AvailabilityCondition,
    MatchingCondition,
    BindingCondition,
    GuardWhere,

    SwitchCaseList,
    SwitchCase,
    CaseLabel,
    DefaultLabel,
    CaseItemList,
    CaseItem,

    IfExpr,
    SwitchExpr,
    Infix,
    Ternary,
    As,
    Is,
    BinaryOperator,
    Assignment,
    ArrowOperator,
    PendingTernary,
    PendingIs,
    PendingAs,
    Try,
    Await,
    Unsafe,
    Borrow,
    Copy,
    Consume,
    PackElementExpr,
    PackExpansionExpr,
    InOut,
    PrefixOperator,
    PostfixOperator,
    MemberAccess,
    PostfixIfConfig,
    Call,
    SubscriptCall,
    TrailingClosureList,
    TrailingClosure,
    OptionalChaining,
    ForceUnwrap,
    GenericSpecialization,
    Reference,
    NameArguments,
    NameArgument,
    Super,
    Discard,
    Literal,
    StringLiteral,
    TypeExpr,
    PatternExpr,
    Tuple,
    Array,
    Dictionary,
    ArrayList,
    ArrayElement,
    DictionaryList,
    DictionaryElement,
    ArgumentList,
    Argument,
    MacroExpansion,
    KeyPath,
    KeyPathComponent,
    KeyPathSubscript,
    Closure,
    ClosureSignature,
    CaptureClause,
    CaptureList,
    Capture,
    CaptureSpecifier,
    ShorthandParameterList,
    ShorthandParameter,
    ClosureParameterClause,

    IdentifierPattern,
    WildcardPattern,
    TuplePattern,
    TuplePatternList,
    TuplePatternElement,
    ValueBindingPattern,
    IsPattern,
    ExpressionPattern,

    IdentifierType,
    MemberType,
    MetatypeType,
    OptionalType,
    TupleType,
    TupleTypeList,
    TupleTypeElement,
    FunctionType,
    ArrayType,
    DictionaryType,
    InlineArrayType,
    CompositionType,
    CompositionElement,
    SomeOrAnyType,
    SuppressedType,
    AttributedType,
    SpecifierList,
    Specifier,
    PackElementType,
    PackExpansionType,
    NamedOpaqueType,
    GenericArgumentClause,
    GenericArgument,
}

/// A token or a node below another node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Child(u32);

const NODE: u32 = 1 << 31;

impl Child {
    pub fn token(index: u32) -> Self {
        Self(index)
    }

    pub fn node(id: Id) -> Self {
        Self(id | NODE)
    }

    pub fn as_token(self) -> Option<u32> {
        (self.0 & NODE == 0).then_some(self.0)
    }

    pub fn as_node(self) -> Option<Id> {
        (self.0 & NODE != 0).then_some(self.0 & !NODE)
    }
}

#[derive(Debug, Clone, Copy)]
struct Record {
    kind: Node,
    parent: Id,
    start: u32,
    end: u32,
    first: u32,
    last: u32,
}

/// The syntax of a file. The last node is the file.
#[derive(Debug, Default)]
pub struct Tree {
    pub tokens: Vec<Token>,
    records: Vec<Record>,
    children: Vec<Child>,
}

impl Tree {
    pub fn clear(&mut self) {
        self.tokens.clear();
        self.records.clear();
        self.children.clear();
    }

    pub fn count(&self) -> usize {
        self.records.len()
    }

    pub(super) fn has_same_nodes(&self, other: &Self) -> bool {
        let kinds = self.records.iter().map(|record| record.kind);
        kinds.eq(other.records.iter().map(|record| record.kind))
    }

    pub fn add(&mut self, kind: Node, children: &[Child]) -> Child {
        let id = self.records.len() as Id;
        let start = self.children.len() as u32;
        self.children.extend_from_slice(children);
        self.records.push(Record {
            kind,
            parent: NONE,
            start,
            end: self.children.len() as u32,
            first: NONE,
            last: NONE,
        });
        for child in children {
            if let Some(node) = child.as_node() {
                self.records[node as usize].parent = id;
            }
        }
        self.find_ends(id);
        Child::node(id)
    }

    fn find_ends(&mut self, id: Id) {
        let children = self.children(id);
        let first = children
            .iter()
            .map(|child| child.as_node().map_or(child.0, |node| self.first(node)))
            .find(|token| *token != NONE);
        let last = children
            .iter()
            .rev()
            .map(|child| child.as_node().map_or(child.0, |node| self.last(node)))
            .find(|token| *token != NONE);
        let record = &mut self.records[id as usize];
        record.first = first.unwrap_or(NONE);
        record.last = last.unwrap_or(NONE);
    }

    /// Puts another node where the last child of `id` was.
    pub fn replace_last(&mut self, id: Id, child: Child) {
        let end = self.records[id as usize].end as usize;
        self.children[end - 1] = child;
        if let Some(node) = child.as_node() {
            self.records[node as usize].parent = id;
        }
        self.find_ends(id);
    }

    pub fn kind(&self, id: Id) -> Node {
        self.records[id as usize].kind
    }

    pub fn is(&self, id: Id, kind: Node) -> bool {
        self.kind(id) == kind
    }

    pub fn parent(&self, id: Id) -> Option<Id> {
        let parent = self.records[id as usize].parent;
        (parent != NONE).then_some(parent)
    }

    pub fn parent_is(&self, id: Id, kind: Node) -> bool {
        self.parent(id).is_some_and(|parent| self.is(parent, kind))
    }

    /// The first token below a node, or `NONE`.
    pub fn first(&self, id: Id) -> u32 {
        self.records[id as usize].first
    }

    /// The last token below a node, or `NONE`.
    pub fn last(&self, id: Id) -> u32 {
        self.records[id as usize].last
    }

    pub fn children(&self, id: Id) -> &[Child] {
        let record = &self.records[id as usize];
        &self.children[record.start as usize..record.end as usize]
    }

    pub fn nodes(&self, id: Id) -> impl DoubleEndedIterator<Item = Id> + '_ {
        self.children(id).iter().filter_map(|child| child.as_node())
    }

    pub fn is_empty(&self, id: Id) -> bool {
        self.children(id).is_empty()
    }

    pub fn child(&self, id: Id, kind: Node) -> Option<Id> {
        self.nodes(id).find(|node| self.is(*node, kind))
    }

    /// The first token of a kind right below a node, or `NONE`.
    pub fn token(&self, id: Id, kind: Kind) -> u32 {
        self.children(id)
            .iter()
            .filter_map(|child| child.as_token())
            .find(|token| self.tokens[*token as usize].kind == kind)
            .unwrap_or(NONE)
    }

    pub fn has_token(&self, id: Id, kind: Kind) -> bool {
        self.token(id, kind) != NONE
    }

    pub fn direct_tokens(&self, id: Id) -> impl Iterator<Item = u32> + '_ {
        self.children(id)
            .iter()
            .filter_map(|child| child.as_token())
    }

    pub fn token_kind(&self, token: u32) -> Option<Kind> {
        self.tokens.get(token as usize).map(|token| token.kind)
    }

    /// The word right below a node that reads `word`, or `NONE`.
    pub fn word(&self, id: Id, word: &str, source: &str) -> u32 {
        self.direct_tokens(id)
            .find(|token| self.tokens[*token as usize].text(source) == word)
            .unwrap_or(NONE)
    }
}
