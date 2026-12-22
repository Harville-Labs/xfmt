use super::head::Head;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Module,
    Function,
    Class,
    Clause,
    Match,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Previous {
    Nothing,
    Docstring,
    DocstringComment,
    Definition,
    EndsInDefinition,
    StubFunction,
    Import,
    Decorator,
    DecoratorComment,
    Comment,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Next {
    Comment,
    LastComment,
    DefinitionComment,
    StatementComment,
    ImportComment,
    Definition,
    Decorator,
    Import,
    Branch,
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
