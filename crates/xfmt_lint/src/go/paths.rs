use std::rc::Rc;

use xfmt_format::go::{At, File, Id, Kind, List, Node, Tree};

use super::{
    graph::{Graph, Use},
    names::{self, Names},
    needs::Wanted,
    scopes::{Scopes, Type},
};
use crate::{
    interner::WordMap,
    summary::{Dropped, Spot, Spots},
};

/// What `break` and `continue` can leave.
struct Target<'a> {
    label: Option<&'a str>,
    end: u32,
    /// Where the next round starts, if this is a loop.
    round: Option<u32>,
}

/// Follows the statements of a function in every order that they can run in.
pub(super) struct Paths<'a> {
    pub(super) source: &'a str,
    pub(super) file: &'a File,
    pub(super) names: Rc<Names<'a>>,
    pub(super) scopes: Scopes<'a>,
    pub(super) graph: Graph,
    pub(super) waiting: Vec<Id>,
    pub(super) wanted: u128,
    /// Whether values can hold something to look at.
    pub(super) reads_values: bool,
    /// The calls whose results the file drops, unless that is fine there.
    pub(super) dropped: Option<Vec<Dropped>>,
    pub(super) spots: Spots<'a>,
    targets: Vec<Target<'a>>,
    labels: WordMap<'a, u32>,
    /// The label of the statement that comes next.
    label: Option<&'a str>,
    /// The named results of the current function.
    results: Vec<u32>,
}

impl<'a> Paths<'a> {
    pub(super) fn new(
        source: &'a str,
        file: &'a File,
        names: Rc<Names<'a>>,
        keeps_dropped: bool,
    ) -> Self {
        Self {
            source,
            file,
            names,
            scopes: Scopes::default(),
            graph: Graph::default(),
            waiting: Vec::new(),
            wanted: 0,
            reads_values: false,
            dropped: keeps_dropped.then(Vec::new),
            spots: Spots::new(source.as_bytes(), Spot { line: 1, column: 1 }),
            targets: Vec::new(),
            labels: WordMap::default(),
            label: None,
            results: Vec::new(),
        }
    }

    /// Goes through a declaration, and calls `report` with each value that nothing reads.
    pub(super) fn follow(&mut self, wanted: Wanted, report: impl FnMut(At)) {
        self.scopes.clear();
        self.graph.clear();
        self.wanted = wanted.names;
        self.reads_values = wanted.names != 0 || wanted.has_function;
        let declaration = wanted.declaration;
        match self.tree().node(declaration) {
            Node::Method {
                receiver,
                signature,
                body: Some(body),
                ..
            } => self.function(receiver, signature, body),
            Node::Group { specs, .. } if self.source_has_function(declaration) => {
                for &spec in self.items(specs) {
                    if let Node::Values { values, .. } = self.tree().node(spec) {
                        self.read_all(values);
                    }
                }
            }
            _ => return,
        }
        if self.scopes.has_too_many {
            return;
        }
        let variables = &self.scopes.variables;
        let is_followed = |variable: u32| !variables[variable as usize].is_shared;
        self.graph.find_unread(variables.len(), is_followed, report);
    }

    fn source_has_function(&self, id: Id) -> bool {
        let (first, last) = (self.tree().first(id), self.tree().last(id));
        let tokens = &self.file.tokens()[first.index()..=last.index()];
        tokens.iter().any(|token| token.kind == Kind::Func)
    }

    pub(super) fn tree(&self) -> &'a Tree {
        &self.file.tree
    }

    pub(super) fn items(&self, list: List) -> &'a [Id] {
        self.tree().items(list)
    }

    pub(super) fn text(&self, at: At) -> &'a str {
        names::text(self.source, self.file, at)
    }

    pub(super) fn kind(&self, at: At) -> Kind {
        self.file.tokens()[at.index()].kind
    }

    fn function(&mut self, receiver: Option<Id>, signature: Id, body: Id) {
        let outer = self.scopes.open();
        let labels = std::mem::take(&mut self.labels);
        let targets = std::mem::take(&mut self.targets);
        let outer_results = std::mem::take(&mut self.results);
        self.label = None;
        if let Some(receiver) = receiver {
            self.declare_fields(receiver);
        }
        if let Node::Signature {
            parameters,
            results,
            ..
        } = self.tree().node(signature)
        {
            self.declare_fields(parameters);
            let first = self.scopes.variables.len();
            if let Some(results) = results {
                self.declare_fields(results);
            }
            let results = first..self.scopes.variables.len();
            self.results
                .extend(results.filter_map(|at| u32::try_from(at).ok()));
        }
        if let Node::Block(list) = self.tree().node(body) {
            self.statements(list);
        }
        self.results = outer_results;
        self.targets = targets;
        self.labels = labels;
        self.scopes.close(outer);
    }

    /// Goes through a function inside another one, which can run at any time.
    pub(super) fn literal(&mut self, signature: Id, body: Id) {
        let outer = self.graph.current();
        let function = self.scopes.enter_function();
        self.graph.start_unreachable();
        self.function(None, signature, body);
        self.scopes.return_to(function);
        let after = self.graph.block();
        self.graph.start(after);
        self.graph.link(outer, after);
    }

    fn declare_fields(&mut self, fields: Id) {
        let Node::Parameters { fields, .. } = self.tree().node(fields) else {
            return;
        };
        for &field in self.items(fields) {
            if let Node::Field { names, of, .. } = self.tree().node(field) {
                for &name in self.items(names) {
                    let name = self.text(self.tree().first(name));
                    self.scopes.declare(name, Type::Written(of));
                }
            }
        }
    }

    fn statements(&mut self, list: List) {
        for &statement in self.items(list) {
            self.statement(statement);
        }
    }

    fn block(&mut self, list: List) {
        let outer = self.scopes.open();
        self.statements(list);
        self.scopes.close(outer);
    }

    pub(super) fn statement(&mut self, id: Id) {
        let label = self.label.take();
        match self.tree().node(id) {
            Node::Block(list) => self.block(list),
            Node::Expression(value) => {
                self.note_dropped(value, false);
                self.read(value);
            }
            Node::Go(value) => {
                self.note_dropped(value, true);
                self.read(value);
            }
            Node::Defer(value) => {
                self.note_dropped(value, true);
                self.read(value);
                for &result in &self.results {
                    self.scopes.share(result);
                }
            }
            Node::Declaration(group) => self.declaration(group),
            Node::Assign {
                left,
                operator,
                right,
            } => self.assign(left, operator, right),
            Node::Step { target, .. } => self.change(target),
            Node::Send { channel, value, .. } => {
                self.read(channel);
                self.read(value);
            }
            Node::Return(values) => self.leave_function(values),
            Node::Branch(to) => self.branch(self.kind(self.tree().first(id)), to),
            Node::Labeled { statement, .. } => {
                let name = self.text(self.tree().first(id));
                let start = self.label_block(name);
                self.graph.leave_for(start);
                self.graph.start(start);
                self.label = Some(name);
                self.statement(statement);
            }
            _ => self.compound(id, label),
        }
    }

    fn compound(&mut self, id: Id, label: Option<&'a str>) {
        let outer = self.scopes.open();
        match self.tree().node(id) {
            Node::If {
                setup,
                condition,
                body,
                otherwise,
            } => {
                self.optional(setup);
                self.read(condition);
                self.choice(body, otherwise);
            }
            Node::For { setup, .. } => {
                self.optional(setup);
                self.repeat(id, label);
            }
            Node::Range { subject, .. } => {
                self.read(subject);
                self.range(id, label);
            }
            Node::Switch { setup, tag, body } => {
                self.optional(setup);
                if let Some(tag) = tag {
                    self.read(tag);
                }
                self.branches(body, label);
            }
            Node::TypeSwitch { setup, guard, body } => {
                self.optional(setup);
                self.guard(guard);
                self.branches(body, label);
            }
            Node::Select(body) => self.branches(body, label),
            _ => {}
        }
        self.scopes.close(outer);
    }

    fn optional(&mut self, statement: Option<Id>) {
        if let Some(statement) = statement {
            self.statement(statement);
        }
    }

    fn choice(&mut self, body: Id, otherwise: Option<Id>) {
        let before = self.graph.current();
        let (inside, after) = (self.graph.block(), self.graph.block());
        self.graph.link(before, inside);
        self.graph.start(inside);
        self.statement(body);
        self.graph.leave_for(after);
        if let Some(otherwise) = otherwise {
            let other = self.graph.block();
            self.graph.link(before, other);
            self.graph.start(other);
            self.statement(otherwise);
            self.graph.leave_for(after);
        } else {
            self.graph.link(before, after);
        }
        self.graph.start(after);
    }

    fn repeat(&mut self, id: Id, label: Option<&'a str>) {
        let Node::For {
            condition,
            step,
            body,
            ..
        } = self.tree().node(id)
        else {
            return;
        };
        let (head, round, after) = (self.graph.block(), self.graph.block(), self.graph.block());
        self.graph.leave_for(head);
        self.graph.start(head);
        if let Some(condition) = condition {
            self.read(condition);
            self.graph.leave_for(after);
        }
        let inside = self.graph.block();
        self.graph.leave_for(inside);
        self.graph.start(inside);
        self.round(body, label, round, after);
        self.graph.leave_for(round);
        self.graph.start(round);
        self.optional(step);
        self.graph.leave_for(head);
        self.graph.start(after);
    }

    fn range(&mut self, id: Id, label: Option<&'a str>) {
        let Node::Range {
            key,
            value,
            operator,
            body,
            ..
        } = self.tree().node(id)
        else {
            return;
        };
        let (head, inside, after) = (self.graph.block(), self.graph.block(), self.graph.block());
        self.graph.leave_for(head);
        self.graph.start(head);
        self.graph.leave_for(after);
        self.graph.leave_for(inside);
        self.graph.start(inside);
        let declares = operator.is_some_and(|operator| self.kind(operator) == Kind::Define);
        for name in [key, value].into_iter().flatten() {
            self.set_by_range(name, declares);
        }
        self.round(body, label, head, after);
        self.graph.leave_for(head);
        self.graph.start(after);
    }

    fn round(&mut self, body: Id, label: Option<&'a str>, round: u32, end: u32) {
        self.targets.push(Target {
            label,
            end,
            round: Some(round),
        });
        self.statement(body);
        self.targets.pop();
    }

    /// Goes through the branches of a `switch` or `select`.
    fn branches(&mut self, body: Id, label: Option<&'a str>) {
        let Node::Block(list) = self.tree().node(body) else {
            return;
        };
        let branches = self.items(list);
        for &branch in branches {
            if let Node::Case { values, .. } = self.tree().node(branch) {
                self.read_all(values);
            }
        }
        let (before, after) = (self.graph.current(), self.graph.block());
        let may_skip_all = !branches.iter().any(|&branch| self.always_takes(branch));
        if may_skip_all {
            self.graph.link(before, after);
        }
        self.targets.push(Target {
            label,
            end: after,
            round: None,
        });
        let mut inside = self.graph.block();
        for &branch in branches {
            self.graph.link(before, inside);
            self.graph.start(inside);
            inside = self.graph.block();
            let outer = self.scopes.open();
            let body = match self.tree().node(branch) {
                Node::Case { body, .. } => body,
                Node::Communication {
                    statement, body, ..
                } => {
                    self.optional(statement);
                    body
                }
                _ => List::default(),
            };
            self.statements(body);
            let goes_on = self
                .items(body)
                .last()
                .is_some_and(|&last| self.kind(self.tree().first(last)) == Kind::Fallthrough);
            self.graph.leave_for(if goes_on { inside } else { after });
            self.scopes.close(outer);
        }
        self.targets.pop();
        self.graph.start(after);
    }

    /// Whether something always runs in a `switch` or `select` with this branch.
    fn always_takes(&self, branch: Id) -> bool {
        matches!(self.tree().node(branch), Node::Communication { .. })
            || self.kind(self.tree().first(branch)) == Kind::Default
    }

    fn leave_function(&mut self, values: List) {
        self.read_all(values);
        if values.is_empty() {
            for &result in &self.results {
                self.graph.add(Use::Read(result));
            }
        }
        self.graph.start_unreachable();
    }

    fn branch(&mut self, kind: Kind, to: Option<At>) {
        let name = to.map(|to| self.text(to));
        let mut targets = self.targets.iter().rev();
        let to = match (kind, name) {
            (Kind::Goto, Some(name)) => Some(self.label_block(name)),
            (Kind::Break, Some(_)) => targets
                .find(|target| target.label == name)
                .map(|target| target.end),
            (Kind::Break, None) => targets.next().map(|target| target.end),
            (Kind::Continue, Some(_)) => targets
                .find(|target| target.label == name)
                .and_then(|target| target.round),
            (Kind::Continue, None) => targets.find_map(|target| target.round),
            _ => return,
        };
        if let Some(to) = to {
            self.graph.leave_for(to);
        }
        self.graph.start_unreachable();
    }

    fn label_block(&mut self, name: &'a str) -> u32 {
        let graph = &mut self.graph;
        *self.labels.entry(name).or_insert_with(|| graph.block())
    }
}
