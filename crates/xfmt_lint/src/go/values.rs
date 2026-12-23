use xfmt_format::go::{At, Id, Kind, List, Node};

use super::{
    graph::Use,
    paths::Paths,
    scopes::{Type, bit},
};

const ERROR_METHOD: &str = "Error";

impl<'a> Paths<'a> {
    pub(super) fn read_all(&mut self, values: List) {
        for &value in self.items(values) {
            self.read(value);
        }
    }

    /// Goes through a value and notes the variables that it reads.
    pub(super) fn read(&mut self, value: Id) {
        if !self.reads_values {
            return;
        }
        let first = self.waiting.len();
        let mut next = Some(value);
        while let Some(id) = next {
            match self.tree().node(id) {
                Node::Literal => {}
                Node::Name => {
                    self.read_name(id);
                }
                Node::Selector { target, name } if self.tree().node(target) == Node::Name => {
                    let variable = self.read_name(target);
                    if self.text(name) != ERROR_METHOD {
                        self.share(variable);
                    }
                }
                Node::Function { signature, body } => self.literal(signature, body),
                node => {
                    self.note_shared(id, node);
                    self.tree().children(id, &mut self.waiting);
                }
            }
            next = (self.waiting.len() > first)
                .then(|| self.waiting.pop())
                .flatten();
        }
    }

    fn read_name(&mut self, id: Id) -> Option<u32> {
        let variable = self.find_wanted(self.text(self.tree().first(id)))?;
        self.graph.add(Use::Read(variable));
        Some(variable)
    }

    fn find_wanted(&mut self, name: &str) -> Option<u32> {
        (self.wanted & bit(name) != 0)
            .then(|| self.scopes.find(name))
            .flatten()
    }

    fn note_set(&mut self, name: &str, variable: u32, at: Option<At>) {
        if self.wanted & bit(name) != 0 {
            self.graph.add(Use::Set(variable, at));
        }
    }

    fn share(&mut self, variable: Option<u32>) {
        if let Some(variable) = variable {
            self.scopes.share(variable);
        }
    }

    /// Notes a variable whose address this takes. A method can do that too, but not the one that
    /// every error has.
    fn note_shared(&mut self, id: Id, node: Node) {
        let holder = match node {
            Node::Unary(inner) if self.kind(self.tree().first(id)) == Kind::And => inner,
            Node::Slice { target, .. } => target,
            Node::Selector { target, name } if self.text(name) != ERROR_METHOD => target,
            _ => return,
        };
        let variable = self.holder(holder);
        self.share(variable);
    }

    /// The variable that `a.b[c]` is a part of.
    fn holder(&mut self, mut id: Id) -> Option<u32> {
        loop {
            id = match self.tree().node(id) {
                Node::Name => return self.find_wanted(self.text(self.tree().first(id))),
                Node::Selector { target, .. } | Node::Index { target, .. } => target,
                Node::Parentheses(inner) => inner,
                _ => return None,
            };
        }
    }

    /// Returns the text of a lone name.
    pub(super) fn name(&self, id: Id) -> Option<&'a str> {
        (self.tree().node(id) == Node::Name).then(|| self.text(self.tree().first(id)))
    }

    pub(super) fn assign(&mut self, left: List, operator: At, right: List) {
        self.read_all(right);
        let values = self.items(right);
        let declares = self.kind(operator) == Kind::Define;
        for (index, &target) in self.items(left).iter().enumerate() {
            let value = (left.len() == right.len()).then(|| values[index]);
            if declares && let Some(name) = self.name(target) {
                self.define(name, target, value, values.get(index).copied());
            } else if self.kind(operator) == Kind::Assign {
                self.set(target);
            } else {
                self.change(target);
            }
        }
    }

    /// Handles a name before `:=`. The `value` is all that it gets, and `given` is at its place on the
    /// other side, as `b.(T)` is for `a` in `a, ok := b.(T)`.
    fn define(&mut self, name: &'a str, target: Id, value: Option<Id>, given: Option<Id>) {
        if name == "_" {
            return;
        }
        if self.scopes.is_declared_here(name) {
            self.set(target);
            return;
        }
        let of = given.map_or(Type::Unknown, |given| self.type_of(given));
        let variable = self.scopes.declare(name, of);
        if !value.is_some_and(|value| self.is_zero(value)) {
            self.note_set(name, variable, Some(self.tree().first(target)));
        }
    }

    /// Handles a target of `=`.
    fn set(&mut self, target: Id) {
        let Some(name) = self.name(target) else {
            self.read(target);
            return;
        };
        if let Some(variable) = self.find_wanted(name) {
            self.note_set(name, variable, Some(self.tree().first(target)));
        }
    }

    /// Handles `a++` and `a += b`, which read the variable first.
    pub(super) fn change(&mut self, target: Id) {
        self.read(target);
        if self.name(target).is_some() {
            self.set(target);
        }
    }

    pub(super) fn set_by_range(&mut self, target: Id, declares: bool) {
        let Some(name) = self.name(target) else {
            self.read(target);
            return;
        };
        let variable = if declares {
            Some(self.scopes.declare(name, Type::Unknown))
        } else {
            self.find_wanted(name)
        };
        if let Some(variable) = variable {
            self.note_set(name, variable, None);
        }
    }

    /// Handles `a := b.(type)`.
    pub(super) fn guard(&mut self, guard: Id) {
        let Node::Assign { left, right, .. } = self.tree().node(guard) else {
            self.statement(guard);
            return;
        };
        self.read_all(right);
        for &name in self.items(left) {
            let name = self.text(self.tree().first(name));
            self.scopes.declare(name, Type::Unknown);
        }
    }

    pub(super) fn declaration(&mut self, group: Id) {
        let Node::Group { specs, .. } = self.tree().node(group) else {
            return;
        };
        let is_variable = self.kind(self.tree().first(group)) == Kind::Var;
        for &spec in self.items(specs) {
            match self.tree().node(spec) {
                Node::Values {
                    names, of, values, ..
                } if is_variable => self.declare_variables(names, of, values),
                Node::Values { names, .. } => {
                    for &name in self.items(names) {
                        self.scopes.cover(self.text(self.tree().first(name)));
                    }
                }
                Node::Type { .. } => self.scopes.cover(self.text(self.tree().first(spec))),
                _ => {}
            }
        }
    }

    fn declare_variables(&mut self, names: List, of: Option<Id>, values: List) {
        self.read_all(values);
        let set_to = self.items(values);
        for (index, &name) in self.items(names).iter().enumerate() {
            let value = (names.len() == values.len()).then(|| set_to[index]);
            let known = of.map(Type::Written);
            let known = known.or_else(|| value.map(|value| self.type_of(value)));
            let at = self.tree().first(name);
            let variable = self
                .scopes
                .declare(self.text(at), known.unwrap_or(Type::Unknown));
            let is_set = !values.is_empty() && !value.is_some_and(|value| self.is_zero(value));
            if is_set {
                self.note_set(self.text(at), variable, Some(at));
            }
        }
    }

    /// The type that a value names, as in `T{}`, `&T{}`, `new(T)` or `a.(T)`.
    fn type_of(&self, value: Id) -> Type {
        let mut value = self.tree().bare(value);
        if let Node::Unary(inner) = self.tree().node(value)
            && self.kind(self.tree().first(value)) == Kind::And
        {
            value = self.tree().bare(inner);
        }
        let of = match self.tree().node(value) {
            Node::Composite { of, .. } => of,
            Node::Assertion { asserted, .. } => asserted,
            Node::Call {
                function,
                arguments,
                ..
            } if self.name(function) == Some("new") => self.items(arguments).first().copied(),
            _ => None,
        };
        of.map_or(Type::Unknown, Type::Written)
    }

    /// Whether a value is what the variable would hold anyway, which only makes its type clear.
    fn is_zero(&self, value: Id) -> bool {
        let value = match self.tree().node(value) {
            Node::Call { arguments, .. } if arguments.len() == 1 => self.items(arguments)[0],
            _ => value,
        };
        let is_plain = matches!(self.tree().node(value), Node::Literal | Node::Name);
        let text = self.text(self.tree().first(value));
        is_plain
            && matches!(
                text,
                "0" | "0.0" | "0." | ".0" | "\"\"" | "``" | "false" | "nil"
            )
    }
}
