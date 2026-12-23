macro_rules! rules {
    ($($rule:ident $name:literal)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Rule { $($rule),* }

        impl Rule {
            pub const ALL: &'static [Self] = &[$(Self::$rule),*];

            pub fn name(self) -> &'static str {
                match self { $(Self::$rule => $name),* }
            }

            pub fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|rule| rule.name() == name)
            }
        }
    };
}

rules! {
    Comment "comment"
    Suppression "suppression"
    FileLength "file-length"
    Nesting "nesting"
    SwallowedError "swallowed-error"
    BroadCatch "broad-catch"
    Placeholder "placeholder"
    Debug "debug"
    SkippedTest "skipped-test"
    UntypedEscape "untyped-escape"
    ScatteredEnvironment "scattered-environment"
    MergeConflict "merge-conflict"
    UnusedImport "unused-import"
    UnsortedImports "unsorted-imports"
    UnusedVariable "unused-variable"
    UndefinedName "undefined-name"
    UndefinedExport "undefined-export"
    Redefinition "redefinition"
    StarImport "star-import"
    MutableDefault "mutable-default"
    SingletonComparison "singleton-comparison"
    LiteralIdentity "literal-identity"
    NanComparison "nan-comparison"
    NegatedOperator "negated-operator"
    EmptyFString "empty-f-string"
    TupleCondition "tuple-condition"
    DuplicateKey "duplicate-key"
    Unreachable "unreachable"
    FinallyExit "finally-exit"
    RaiseNotImplemented "raise-not-implemented"
    SelfAssignment "self-assignment"
    UselessExpression "useless-expression"
    BlockingSleep "blocking-sleep"
    DanglingTask "dangling-task"
    NaiveUtc "naive-utc"
    BroadRaises "broad-raises"
    LooseEquality "loose-equality"
    Var "var"
    PreferConst "prefer-const"
    AssignmentInCondition "assignment-in-condition"
    EmptyBlock "empty-block"
    DuplicateCase "duplicate-case"
    CollapsibleIf "collapsible-if"
    NeedlessBool "needless-bool"
    BoolComparison "bool-comparison"
    FilterNext "filter-next"
    NthZero "nth-zero"
    EmptyFormat "empty-format"
    NeedlessReturn "needless-return"
    RepeatedField "repeated-field"
    UnknownType "unknown-type"
    AsyncExecutor "async-executor"
    UnboundedWrite "unbounded-write"
    HeaderNamespace "header-namespace"
    MemsetLength "memset-length"
    CatchByValue "catch-by-value"
    IncludeGuard "include-guard"
    UndefinedAlias "undefined-alias"
    AmbiguousBoolean "ambiguous-boolean"
    ShellInjection "shell-injection"
    DynamicCode "dynamic-code"
    SqlInjection "sql-injection"
    UnsafeLoad "unsafe-load"
    UnverifiedTls "unverified-tls"
    Secret "secret"
    RawHtml "raw-html"
    PredictableFile "predictable-file"
    WeakRandom "weak-random"
    IdenticalBranches "identical-branches"
    SameOperands "same-operands"
    SingleIteration "single-iteration"
    Fallthrough "fallthrough"
    MacroParentheses "macro-parentheses"
    LostRealloc "lost-realloc"
    DuplicateInclude "duplicate-include"
    Unwrap "unwrap"
    LockAcrossAwait "lock-across-await"
    MissingTruncate "missing-truncate"
    QuestionMark "question-mark"
    OwnedParameter "owned-parameter"
    StaticLifetime "static-lifetime"
}
