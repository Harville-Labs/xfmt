use super::head::Head;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Module,
    Function,
    Class,
    /// The body of `if`, `for`, `with` and the like.
    Clause,
    Match,
}

/// What came before a statement in its own block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Previous {
    Nothing,
    Docstring,
    DocstringComment,
    Definition,
    /// A statement such as `if` whose last line belongs to a definition inside it.
    EndsInDefinition,
    /// A function whose whole body is `...` on the same line.
    StubFunction,
    Import,
    Decorator,
    DecoratorComment,
    Comment,
    Other,
}

/// What a comment or statement is about to add to a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Next {
    /// A comment that stands alone, or belongs to an ordinary statement.
    Comment,
    /// A comment with no statement after it in its block.
    LastComment,
    /// The first comment directly above a definition.
    DefinitionComment,
    /// The first comment directly above an ordinary statement.
    StatementComment,
    ImportComment,
    Definition,
    Decorator,
    Import,
    /// `else`, `except` and the like.
    Branch,
    /// Follows a comment with nothing between them.
    Attached,
    Docstring,
    Statement,
}

impl Next {
    pub(super) fn of(head: Head) -> Self {
        match head {
            Head::Def | Head::Class => Self::Definition,
            Head::Decorator => Self::Decorator,
            Head::Import | Head::From => Self::Import,
            head if head.is_clause() => Self::Branch,
            _ => Self::Statement,
        }
    }
}

impl Scope {
    fn most(self) -> u32 {
        if self == Self::Module { 2 } else { 1 }
    }
}

/// Returns how many blank lines go between two neighbours that had `newlines` line breaks
/// between them.
pub(super) fn between(scope: Scope, previous: Previous, next: Next, newlines: u32) -> u32 {
    let kept = newlines.saturating_sub(1).min(scope.most());
    let is_definition = matches!(
        next,
        Next::Definition | Next::DefinitionComment | Next::Decorator
    );
    match (previous, next) {
        (Previous::Decorator, _) | (_, Next::Attached) => 0,
        (Previous::Nothing, Next::Docstring) => 0,
        (Previous::DecoratorComment, _) | (_, Next::Branch) => kept,
        (Previous::Nothing, _) => match (scope, next) {
            (Scope::Function, _) => kept,
            (Scope::Clause | Scope::Match, Next::Definition | Next::Decorator) => 1,
            _ => 0,
        },
        (Previous::StubFunction, _) if is_definition && newlines < 2 => 0,
        (Previous::Definition | Previous::StubFunction, _) => scope.most(),
        (_, _) if is_definition => scope.most(),
        (Previous::Docstring, _) if scope == Scope::Class => 1,
        (Previous::DocstringComment, Next::Statement | Next::Import) => kept.min(1),
        (Previous::Docstring, Next::Comment | Next::LastComment) if scope == Scope::Module => kept,
        (Previous::Docstring, _) if scope == Scope::Module => 1,
        (Previous::Import, Next::Import | Next::Comment | Next::LastComment) => kept,
        (Previous::EndsInDefinition, Next::LastComment) => kept,
        (Previous::EndsInDefinition, Next::Comment) => kept.max(1),
        (Previous::EndsInDefinition, _) => scope.most(),
        (Previous::Import, _) => kept.max(1),
        _ => kept,
    }
}
