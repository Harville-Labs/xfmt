use xfmt_format::luau::{Dialect, Id, Node};

use super::Check;
use crate::{Rule, placeholder};

const DROPPED: &str = "This drops the error, so nobody learns that it failed. Read the result, as in `local ok, problem = pcall(...)`, and handle or log the problem.";
const DYNAMIC: &str = "This runs text as code, so whoever writes the text runs what they like. Pick a function by name from a table.";
/// Calls that the task library or a newer function replaced, with what to write now.
const OLD: &[(&str, &str)] = &[
    ("Delay", "task.delay"),
    ("Spawn", "task.spawn"),
    ("Wait", "task.wait"),
    ("delay", "task.delay"),
    ("spawn", "task.spawn"),
    ("wait", "task.wait"),
];
/// Parts of names of calls that clean up, wait or stop, where a failure changes nothing.
const HARMLESS: &[&str] = &[
    "cancel",
    "cleanup",
    "close",
    "disconnect",
    "destroy",
    "log",
    "print",
    "remove",
    "stop",
    "warn",
];

impl Check<'_> {
    pub(super) fn check_dropped(&mut self, statement: Id) {
        let chain = self.tree.children(statement)[0];
        let arguments = match self.global_call(chain) {
            Some(("pcall", arguments)) => arguments,
            Some(("xpcall", arguments)) if arguments.len() < 2 => arguments,
            _ => return,
        };
        let tokens = self.tree.tokens_of(statement);
        let at = |token: u32| self.tree.tokens[token as usize];
        let range = at(tokens.start).start as usize..at(tokens.end - 1).end as usize;
        let is_harmless = arguments
            .first()
            .is_some_and(|&function| self.is_harmless(function));
        if !(self.is_test || is_harmless || self.text.is_explained(range)) {
            self.report(Rule::SwallowedError, statement, DROPPED);
        }
    }

    /// Whether a function only cleans up, going by the names of what it calls.
    fn is_harmless(&self, function: Id) -> bool {
        if !self.tree.is(function, Node::Closure) {
            let last = self.tree.tokens_of(function).end - 1;
            return names_harmless(self.word(last));
        }
        let mut calls = 0;
        let all = self.within(function).all(|id| {
            let name = match self.tree.kind(id) {
                Node::Call => self.tree.tokens_of(id).start - 1,
                Node::Method => self.tree.tokens_of(id).start + 1,
                _ => return true,
            };
            calls += 1;
            names_harmless(self.word(name))
        });
        all && calls > 0
    }

    pub(super) fn check_call(&mut self, chain: Id) {
        if let Some((name, arguments)) = self.first_call(chain) {
            let written = arguments
                .first()
                .is_none_or(|&text| self.tree.is(text, Node::Literal));
            if name == "loadstring" && !written {
                self.report(Rule::DynamicCode, chain, DYNAMIC);
            }
            self.check_old(chain, name);
        }
        self.check_format(chain);
    }

    fn check_old(&mut self, chain: Id, name: &str) {
        let Some((_, new)) = OLD.iter().find(|(old, _)| *old == name) else {
            return;
        };
        if self.dialect == Dialect::Luau {
            let message = format!(
                "`{name}` is deprecated. It can run late when the game is busy. Use `{new}`."
            );
            self.report(Rule::DeprecatedCall, chain, message);
        }
    }

    /// Reports `string.format` with more or fewer values than its text takes.
    fn check_format(&mut self, chain: Id) {
        let Some((text, values)) = self.format(chain) else {
            return;
        };
        let Some(count) = self.string(text).and_then(placeholder::percents) else {
            return;
        };
        let has_more = values
            .last()
            .is_some_and(|&last| self.has_many_values(last));
        let is_wrong = if has_more {
            values.len() > count + 1
        } else {
            values.len() != count
        };
        if is_wrong {
            let message = format!(
                "The format takes {count} values, but gets {}. Add or remove the ones that don't match.",
                values.len()
            );
            self.report(Rule::FormatArguments, chain, message);
        }
    }

    /// The text and the values of `string.format(text, ...)` or `(text):format(...)`.
    fn format(&self, chain: Id) -> Option<(Id, &[Id])> {
        match *self.tree.children(chain) {
            [base, member, call]
                if self.global(base) == Some("string")
                    && self.tree.is(call, Node::Call)
                    && self.tree.tokens_of(member).len() == 2
                    && self.word(self.tree.tokens_of(member).start + 1) == "format" =>
            {
                let (&text, values) = self.arguments(call).split_first()?;
                Some((text, values))
            }
            [base, call]
                if self.tree.is(call, Node::Method)
                    && self.word(self.tree.tokens_of(call).start + 1) == "format" =>
            {
                Some((self.tree.without_parentheses(base), self.arguments(call)))
            }
            _ => None,
        }
    }
}

fn names_harmless(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    HARMLESS.iter().any(|part| name.contains(part))
}
