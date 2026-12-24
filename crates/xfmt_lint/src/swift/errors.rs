use xfmt_format::swift::{Id, Kind, Node};

use super::Check;
use crate::Rule;

const EMPTY_CATCH: &str = "This drops the error, so nobody learns that it failed. Handle it, throw it, or catch only the error you expect.";
const DROPPED: &str = "`try?` on its own drops the error, so nobody learns that it failed. Use `do` and `catch`, or write `_ = try?` if the error really doesn't matter.";
const TASK: &str = "An error in this `Task` disappears, because nothing waits for its result. Catch it inside the `Task`.";
const LOST: &str = "This throws a new error and drops the one it caught, which says what went wrong. Pass it on, as in `throw LoadError.unreadable(error)`, or log it first.";
const HIDDEN: &str = "This turns every error into an empty value, so the caller can't tell a failure from a real answer. Throw the error, or catch only the one you expect.";

/// Parts of names of calls that clean up, wait or stop, where a failure changes nothing.
const HARMLESS: &[&str] = &[
    "sleep",
    "remove",
    "delete",
    "unlink",
    "close",
    "cancel",
    "finish",
    "shutdown",
    "stop",
    "wait",
    "cleanup",
    "disconnect",
    "log",
];
/// Parts of calls that open, seal, sign or verify something.
const CRYPTOGRAPHY: &[&str] = &[
    "AES.",
    "ChaChaPoly.",
    "SecretBox.",
    ".sign(",
    ".signature(for:",
];
/// Calls in a `Task` that only throw when the task is cancelled.
const CANCELLED: &[&str] = &["sleep", "checkCancellation"];
/// Parts of names of calls that write down an error.
const LOGS: &[&str] = &[
    "error", "log", "print", "warn", "fault", "critical", "report",
];

impl Check<'_> {
    pub(super) fn check_catch(&mut self, id: Id) {
        let Some(body) = self.tree.child(id, Node::CodeBlock) else {
            return;
        };
        if self.place.holds_test_code || self.has_comment(id) {
            return;
        }
        let catches_all = self.catches_all(id);
        let statements = self.statements(body);
        if statements.is_empty() {
            if catches_all {
                self.report(Rule::SwallowedError, id, EMPTY_CATCH);
            }
            return;
        }
        if catches_all && self.ends_in_nothing_after_log(&statements) {
            self.report(Rule::HiddenFailure, id, HIDDEN);
        }
        if catches_all && self.replaces_error(id, body) {
            self.report(Rule::LostCause, id, LOST);
        }
    }

    /// Whether a handler throws an error of its own without a word about the one it caught.
    fn replaces_error(&self, clause: Id, body: Id) -> bool {
        let item = self
            .tree
            .nodes(clause)
            .find(|&id| self.tree.is(id, Node::CatchItem));
        let name = item.map_or("error", |item| self.word(self.tree.last(item)));
        let throws = self.statements(body).into_iter().any(|item| {
            self.inner(item)
                .is_some_and(|inner| self.tree.is(inner, Node::ThrowStmt))
        });
        throws
            && !self.guards_cryptography(clause)
            && !self.tokens(body).any(|token| self.mentions(token, name))
    }

    /// Whether the `do` only opens or signs something. Those errors say nothing, so that nobody can
    /// learn from them.
    fn guards_cryptography(&self, clause: Id) -> bool {
        let body = self
            .tree
            .parent(clause)
            .and_then(|statement| self.tree.child(statement, Node::CodeBlock));
        let text = body.map_or("", |body| self.source_of(body));
        CRYPTOGRAPHY.iter().any(|part| text.contains(part))
    }

    /// Whether a token is this name, or a text with it inside.
    fn mentions(&self, token: u32, name: &str) -> bool {
        let word = self.word(token);
        let is_name = |part: &str| part == name;
        word.split(|letter: char| !letter.is_alphanumeric() && letter != '_')
            .any(is_name)
    }

    /// Whether a handler only logs the error and then returns `[]` or the like.
    fn ends_in_nothing_after_log(&self, statements: &[Id]) -> bool {
        let Some((&last, logs)) = statements.split_last() else {
            return false;
        };
        let is_log = |&item: &Id| {
            self.inner(item).is_some_and(|call| {
                let name = self.callee(call).to_ascii_lowercase();
                self.tree.is(call, Node::Call) && LOGS.iter().any(|log| name.contains(log))
            })
        };
        let value = self.inner(last);
        let is_empty = value.is_some_and(|value| {
            self.tree.is(value, Node::ReturnStmt)
                && matches!(
                    self.source_of(value).trim_start_matches("return").trim(),
                    "[]" | "[:]" | "\"\"" | "0"
                )
        });
        is_empty && !logs.is_empty() && logs.iter().all(is_log)
    }

    pub(super) fn check_item(&mut self, item: Id) {
        let Some(inner) = self.inner(item) else {
            return;
        };
        if self.place.holds_test_code {
            return;
        }
        match self.tree.kind(inner) {
            Node::Try if self.tree.has_token(inner, Kind::PostfixQuestion) => {
                if self.is_dropped(item)
                    && !self.is_harmless(inner)
                    && !self.is_explained(item)
                    && !self.throws_after(item)
                {
                    self.report(Rule::SwallowedError, inner, DROPPED);
                }
            }
            Node::Call
                if self.starts_task(inner) && self.is_dropped(item) && self.loses_error(inner) =>
            {
                self.report(Rule::SwallowedError, inner, TASK);
            }
            _ => {}
        }
    }

    /// Whether the block of a statement throws anyway, so that this only cleans up.
    fn throws_after(&self, item: Id) -> bool {
        let list = self.tree.parent(item);
        let last = list.and_then(|list| self.tree.nodes(list).next_back());
        let last = last.and_then(|last| self.inner(last));
        last.is_some_and(|last| self.tree.is(last, Node::ThrowStmt))
    }

    fn is_explained(&self, item: Id) -> bool {
        let first = self.start(self.tree.first(item));
        let line = self.text.line_start(first);
        let above = self.text.line_start(line.saturating_sub(1));
        self.text.has_comment(above..self.text.line_end(first))
    }

    /// Whether nothing uses the value of a statement. The only one in a closure or in a function
    /// with a result may be what that returns.
    fn is_dropped(&self, item: Id) -> bool {
        let Some(list) = self.tree.parent(item) else {
            return false;
        };
        if self.tree.nodes(list).nth(1).is_some() {
            return true;
        }
        let Some(body) = self.tree.parent(list) else {
            return false;
        };
        let owner = self.tree.parent(body);
        match (self.tree.kind(body), owner) {
            (Node::Closure, Some(call)) => self.starts_task(call) && self.is_unused_call(call),
            (Node::CodeBlock, Some(owner)) => match self.tree.kind(owner) {
                Node::FunctionDecl => !self.returns_value(owner),
                Node::InitDecl | Node::DeinitDecl | Node::DeferStmt | Node::GuardStmt => true,
                Node::ForStmt | Node::WhileStmt | Node::RepeatStmt => true,
                Node::IfExpr => self.tree.parent_is(owner, Node::ExpressionStmt),
                Node::DoStmt | Node::CatchClause => true,
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether a call is a statement of its own, and not the value that a function returns.
    fn is_unused_call(&self, call: Id) -> bool {
        let Some(item) = self.tree.parent(call) else {
            return false;
        };
        if !self.tree.is(item, Node::CodeBlockItem) {
            return false;
        }
        let list = self.tree.parent(item);
        let is_alone = list.is_some_and(|list| self.tree.nodes(list).nth(1).is_none());
        let body = list.and_then(|list| self.tree.parent(list));
        let owner = body.and_then(|body| self.tree.parent(body));
        !(is_alone
            && owner.is_some_and(|owner| {
                self.tree.is(owner, Node::FunctionDecl) && self.returns_value(owner)
            }))
    }

    fn returns_value(&self, function: Id) -> bool {
        let signature = self.tree.child(function, Node::Signature);
        signature.is_some_and(|signature| self.tree.child(signature, Node::ReturnClause).is_some())
    }

    fn is_harmless(&self, attempt: Id) -> bool {
        self.called_names(attempt).any(|name| {
            let name = name.to_ascii_lowercase();
            HARMLESS.iter().any(|part| name.starts_with(part))
        })
    }

    /// The names in front of each opening bracket below a node.
    fn called_names(&self, id: Id) -> impl Iterator<Item = &str> {
        self.tokens(id).skip(1).filter_map(|token| {
            let opens = self.tree.token_kind(token) == Some(Kind::LeftParen);
            opens.then(|| self.word(token - 1))
        })
    }

    pub(super) fn starts_task(&self, call: Id) -> bool {
        let callee = self.tree.nodes(call).next();
        callee.is_some_and(|callee| matches!(self.source_of(callee), "Task" | "Task.detached"))
    }

    /// Whether the closure of a task has a `try` that nothing around it catches.
    fn loses_error(&self, call: Id) -> bool {
        let Some(closure) = self.last_closure(call) else {
            return false;
        };
        let mut waiting = vec![closure];
        while let Some(id) = waiting.pop() {
            let kind = self.tree.kind(id);
            let is_plain_try = kind == Node::Try
                && !self.tree.has_token(id, Kind::PostfixQuestion)
                && !self.tree.has_token(id, Kind::Exclamation);
            if is_plain_try && !self.only_throws_when_cancelled(id) {
                return true;
            }
            for inner in self.tree.nodes(id) {
                let is_caught = kind == Node::DoStmt
                    && self.tree.is(inner, Node::CodeBlock)
                    && self.catches_everything(id);
                let runs_elsewhere = matches!(
                    self.tree.kind(inner),
                    Node::Closure | Node::FunctionDecl | Node::TypeDecl
                );
                if !is_caught && !runs_elsewhere {
                    waiting.push(inner);
                }
            }
        }
        false
    }

    fn only_throws_when_cancelled(&self, attempt: Id) -> bool {
        let mut names = self.called_names(attempt).peekable();
        names.peek().is_some() && names.any(|name| CANCELLED.contains(&name))
    }

    fn catches_everything(&self, statement: Id) -> bool {
        let mut clauses = self.tree.nodes(statement);
        clauses.any(|clause| self.tree.is(clause, Node::CatchClause) && self.catches_all(clause))
    }

    /// Whether this is `catch { ... }` or `catch let error { ... }`.
    fn catches_all(&self, clause: Id) -> bool {
        let mut items = self.tree.nodes(clause);
        items.all(|item| {
            let tokens = self.tokens(item);
            let names_all = tokens.len() == 2
                && matches!(self.word(tokens.start), "let" | "var")
                && self.tree.token_kind(tokens.start + 1) == Some(Kind::Identifier);
            !self.tree.is(item, Node::CatchItem) || names_all
        })
    }
}
