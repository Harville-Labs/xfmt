macro_rules! rules {
    ($($rule:ident $name:literal)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Rule { $($rule),* }

        impl Rule {
            pub fn name(self) -> &'static str {
                match self { $(Self::$rule => $name),* }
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
}
