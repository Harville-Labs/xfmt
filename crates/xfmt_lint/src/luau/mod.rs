//! Checks Luau and Lua files with the tree that the formatter reads.

mod calls;
mod conditions;
mod flow;
mod globals;
mod names;
mod scopes;
mod settings;
mod sizes;
mod tables;
mod tests;

use std::path::Path;

use xfmt_format::luau::{Dialect, File, Id, Kind, Node, Tree};

use self::{
    scopes::{Names, Scopes},
    settings::Settings,
};
use crate::{Finding, Limits, Message, Rule, curly::holds_tests, text::Text};

#[derive(Default)]
pub(crate) struct Luau {
    pub(crate) settings: Settings,
}

struct Check<'a> {
    source: &'a str,
    text: Text<'a>,
    tree: &'a Tree,
    names: Names,
    dialect: Dialect,
    is_test: bool,
    findings: &'a mut Vec<Finding>,
}

impl Luau {
    pub(crate) fn check(
        &mut self,
        path: &Path,
        text: Text,
        dialect: Dialect,
        read: Option<&File>,
        limits: Limits,
        findings: &mut Vec<Finding>,
    ) {
        let Ok(source) = std::str::from_utf8(text.source) else {
            return;
        };
        let mut own = File::new(dialect);
        if read.is_none() && own.read(text.source).is_err() {
            return;
        }
        let tree = &read.unwrap_or(&own).tree;
        let mut check = Check {
            source,
            text,
            tree,
            names: Scopes::read(source, tree),
            dialect,
            is_test: holds_tests(path),
            findings,
        };
        check.check_names(self.settings.globals(path));
        check.check_sizes(limits);
        for id in 0..tree.count() as Id {
            check.node(id);
        }
    }
}

impl<'a> Check<'a> {
    fn node(&mut self, id: Id) {
        match self.tree.kind(id) {
            Node::Block => self.check_flow(id),
            Node::If => self.check_if(id),
            Node::While => self.check_constant(id),
            Node::IfExpression => self.check_choice(id),
            Node::Binary => self.check_operands(id),
            Node::Assignment => self.check_assignment(id),
            Node::Table => self.check_keys(id),
            Node::Cast => self.check_cast(id),
            Node::CallStatement => self.check_dropped(id),
            Node::Chain => {
                self.check_call(id);
                self.check_test(id);
            }
            _ => {}
        }
    }

    fn report(&mut self, rule: Rule, id: Id, message: impl Into<Message>) {
        self.report_at(rule, self.tree.tokens_of(id).start, message);
    }

    fn report_at(&mut self, rule: Rule, token: u32, message: impl Into<Message>) {
        let offset = self.tree.tokens[token as usize].start as usize;
        self.findings.push(Finding::new(rule, offset, message));
    }

    fn word(&self, token: u32) -> &'a str {
        let token = &self.tree.tokens[token as usize];
        &self.source[token.start as usize..token.end as usize]
    }

    fn kind_of(&self, token: u32) -> Kind {
        self.tree.tokens[token as usize].kind
    }

    /// The nodes in a node, itself included. A node comes right after all that it holds.
    fn within(&self, id: Id) -> std::ops::RangeInclusive<Id> {
        let mut first = id;
        while let Some(&child) = self.tree.children(first).first() {
            first = child;
        }
        first..=id
    }

    fn is_same(&self, left: Id, right: Id) -> bool {
        let (left, right) = (self.tree.tokens_of(left), self.tree.tokens_of(right));
        left.len() == right.len() && left.zip(right).all(|(a, b)| self.word(a) == self.word(b))
    }

    /// Whether reading an expression twice may do something twice, or give two values.
    fn has_effects(&self, id: Id) -> bool {
        self.within(id).any(|id| {
            matches!(
                self.tree.kind(id),
                Node::Call | Node::Method | Node::Table | Node::Closure
            )
        })
    }

    fn has_comment(&self, tokens: std::ops::Range<u32>) -> bool {
        let at = |token: u32| self.tree.tokens[token as usize].start as usize;
        self.text.has_comment(at(tokens.start)..at(tokens.end))
    }

    /// The name of a function that the platform or the language has, when an expression is only that
    /// name.
    fn global(&self, id: Id) -> Option<&'a str> {
        let token = self.tree.tokens_of(id).start;
        (self.tree.is(id, Node::Name) && self.names.is_global(token)).then(|| self.word(token))
    }

    /// The function and the arguments of `name(...)`, where nothing in the file declares the name.
    fn global_call(&self, chain: Id) -> Option<(&'a str, &'a [Id])> {
        let is_alone = self.tree.children(chain).len() == 2;
        self.first_call(chain).filter(|_| is_alone)
    }

    /// The same for a call whose result may be called or indexed at once.
    fn first_call(&self, chain: Id) -> Option<(&'a str, &'a [Id])> {
        let &[base, call, ..] = self.tree.children(chain) else {
            return None;
        };
        if !self.tree.is(call, Node::Call) {
            return None;
        }
        Some((self.global(base)?, self.arguments(call)))
    }

    fn arguments(&self, call: Id) -> &'a [Id] {
        let list = self.tree.children(call).last();
        list.map_or(&[], |&list| self.tree.children(list))
    }

    /// The text of a string that is written out, without its quotes.
    fn string(&self, id: Id) -> Option<&'a str> {
        let token = self.tree.tokens_of(id).start;
        if !self.tree.is(id, Node::Literal) || self.kind_of(token) != Kind::String {
            return None;
        }
        let text = self.word(token);
        text.get(1..text.len() - 1)
    }

    /// Whether an expression can stand for any number of values.
    fn has_many_values(&self, id: Id) -> bool {
        let last = self.tree.children(id).last();
        self.tree.is(id, Node::Vararg)
            || last.is_some_and(|&last| matches!(self.tree.kind(last), Node::Call | Node::Method))
                && self.tree.is(id, Node::Chain)
    }
}
