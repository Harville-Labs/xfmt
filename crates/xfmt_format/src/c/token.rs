pub(super) const NONE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    End,
    LineComment,
    BlockComment,
    /// A preprocessor line that is not part of a conditional.
    Directive,
    IfDirective,
    ElseDirective,
    EndDirective,
    /// Lines between format-off markers.
    Verbatim,
    /// Lines that the preprocessor always drops.
    Skipped,
    Name,
    Type,
    Number,
    String,
    Char,
    If,
    Else,
    For,
    While,
    Do,
    Switch,
    Case,
    Default,
    Return,
    Break,
    Goto,
    Sizeof,
    Struct,
    Enum,
    Typedef,
    Extern,
    Qualifier,
    Static,
    Asm,
    Attribute,
    Typeof,
    Requires,
    Namespace,
    Template,
    Typename,
    Using,
    Operator,
    Try,
    Catch,
    Throw,
    New,
    Delete,
    Access,
    Constant,
    Noexcept,
    StaticAssert,
    Alignas,
    Coroutine,
    CppCast,
    OpenParen,
    CloseParen,
    OpenSquare,
    CloseSquare,
    OpenBrace,
    CloseBrace,
    Semicolon,
    Comma,
    Colon,
    Scope,
    Question,
    Dot,
    Arrow,
    PointerToMember,
    Ellipsis,
    Equal,
    Assign,
    OrOr,
    AndAnd,
    Or,
    Xor,
    And,
    Equality,
    Less,
    Greater,
    Relation,
    Spaceship,
    ShiftLeft,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Not,
    Tilde,
    Increment,
    Hash,
    HashHash,
}

/// What a token does in its line, once the line has been read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Plain,
    Pointer,
    Unary,
    Binary,
    ShiftRight,
    ShiftTail,
    TemplateOpen,
    TemplateClose,
    CastClose,
    FunctionTypeOpen,
    TypeOpen,
    AttributeOpen,
    AttributeClose,
    CallOpen,
    DeclarationOpen,
    ControlOpen,
    StartOfName,
    OperatorName,
    CaseColon,
    ConstructorColon,
    InheritanceColon,
    BitFieldColon,
    RangeColon,
    TernaryColon,
    AsmColon,
    DesignatorDot,
    LambdaOpen,
    LambdaClose,
    LambdaBrace,
    Subscript,
    TrailingArrow,
    FunctionBrace,
    ControlBrace,
    BlockBrace,
    RecordBrace,
    NamespaceBrace,
    ExternBrace,
    ListBrace,
    EnumBrace,
    Macro,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Token {
    pub start: u32,
    pub end: u32,
    /// The bracket that pairs with this one, or `NONE`.
    pub mate: u32,
    /// For an opening brace of a nested block, the list of lines inside it.
    pub lines: u32,
    pub kind: Kind,
    pub role: Role,
    /// Line feeds before the token, at most two.
    pub newlines: u8,
    pub space: bool,
    pub must_break: bool,
    pub width: u32,
    /// Where the token starts when its whole line stays on one line, counted from the line's start.
    pub offset: u32,
    /// How many breaks the line needs before this token.
    pub forced: u32,
}

impl Token {
    pub fn text<'a>(&self, source: &'a [u8]) -> &'a [u8] {
        &source[self.start as usize..self.end as usize]
    }

    pub fn is_comment(&self) -> bool {
        matches!(self.kind, Kind::LineComment | Kind::BlockComment)
    }

    /// Whether the token takes whole lines of its own wherever it stands.
    pub fn is_island(&self) -> bool {
        self.is_directive() || matches!(self.kind, Kind::Verbatim | Kind::Skipped)
    }

    pub fn is_directive(&self) -> bool {
        matches!(
            self.kind,
            Kind::Directive | Kind::IfDirective | Kind::ElseDirective | Kind::EndDirective
        )
    }

    pub fn is_literal(&self) -> bool {
        matches!(self.kind, Kind::Number | Kind::String | Kind::Char)
    }
}

pub(super) fn word(text: &[u8], is_cpp: bool) -> Kind {
    match text {
        b"if" => Kind::If,
        b"else" => Kind::Else,
        b"for" | b"foreach" | b"Q_FOREACH" | b"BOOST_FOREACH" => Kind::For,
        b"while" => Kind::While,
        b"do" => Kind::Do,
        b"switch" => Kind::Switch,
        b"case" => Kind::Case,
        b"default" => Kind::Default,
        b"return" => Kind::Return,
        b"break" | b"continue" => Kind::Break,
        b"goto" => Kind::Goto,
        b"sizeof" | b"alignof" | b"_Alignof" | b"__alignof__" | b"__alignof" => Kind::Sizeof,
        b"struct" | b"union" => Kind::Struct,
        b"enum" => Kind::Enum,
        b"typedef" => Kind::Typedef,
        b"extern" => Kind::Extern,
        b"const" | b"volatile" | b"restrict" | b"__restrict" | b"__restrict__" | b"_Nonnull"
        | b"_Nullable" | b"_Null_unspecified" | b"__volatile__" | b"__volatile" | b"__const"
        | b"_Atomic" => Kind::Qualifier,
        b"static" | b"inline" | b"register" | b"__inline" | b"__inline__" | b"_Noreturn"
        | b"_Thread_local" | b"__thread" => Kind::Static,
        b"asm" | b"__asm__" | b"__asm" => Kind::Asm,
        b"__attribute__" | b"__attribute" | b"__declspec" => Kind::Attribute,
        b"__typeof__" | b"__typeof" | b"typeof" => Kind::Typeof,
        b"int" | b"char" | b"void" | b"long" | b"short" | b"unsigned" | b"signed" | b"float"
        | b"double" | b"_Bool" | b"__int128" | b"_Float16" | b"__int64" | b"__float128"
        | b"__signed__" | b"_Complex" => Kind::Type,
        b"_Static_assert" | b"static_assert" => Kind::StaticAssert,
        b"_Alignas" | b"alignas" => Kind::Alignas,
        _ if is_cpp => cpp_word(text),
        _ => Kind::Name,
    }
}

fn cpp_word(text: &[u8]) -> Kind {
    match text {
        b"class" => Kind::Struct,
        b"namespace" => Kind::Namespace,
        b"template" => Kind::Template,
        b"typename" => Kind::Typename,
        b"using" => Kind::Using,
        b"operator" => Kind::Operator,
        b"try" => Kind::Try,
        b"catch" => Kind::Catch,
        b"throw" => Kind::Throw,
        b"new" => Kind::New,
        b"delete" => Kind::Delete,
        b"public" | b"private" | b"protected" => Kind::Access,
        b"true" | b"false" | b"nullptr" | b"this" => Kind::Constant,
        b"bool" | b"wchar_t" | b"char8_t" | b"char16_t" | b"char32_t" | b"auto" => Kind::Type,
        b"decltype" => Kind::Typeof,
        b"noexcept" => Kind::Noexcept,
        b"requires" => Kind::Requires,
        b"virtual" | b"explicit" | b"friend" | b"constexpr" | b"consteval" | b"constinit"
        | b"mutable" | b"thread_local" | b"export" => Kind::Static,
        b"co_return" | b"co_yield" | b"co_await" => Kind::Coroutine,
        b"static_cast" | b"dynamic_cast" | b"reinterpret_cast" | b"const_cast" => Kind::CppCast,
        _ => Kind::Name,
    }
}
