//! Compares a file with its formatted version, so that nothing but the layout changes.

use std::{borrow::Cow, mem::discriminant};

use super::{
    File,
    print::canonical_number,
    token::Kind,
    tree::{At, Id, Node},
};
use crate::Unformattable;

pub(super) const FAILED: Unformattable = Unformattable {
    offset: 0,
    reason: "xfmt could not format it without changing what it does. Please report this",
};

/// A file with its text.
#[derive(Clone, Copy)]
pub(super) struct Side<'a> {
    pub(super) file: &'a File,
    pub(super) source: &'a str,
}

/// What a node says besides the nodes below it.
#[derive(PartialEq, Eq, Default)]
struct Words<'a> {
    texts: [Option<Cow<'a, str>>; 3],
    /// The lengths of its lists and which optional parts it has.
    counts: [usize; 3],
}

impl<'a> Side<'a> {
    pub(super) fn new(file: &'a File, source: &'a str) -> Self {
        Self { file, source }
    }

    /// Fails if `other` says anything else.
    pub(super) fn check(self, other: Side) -> Result<(), Unformattable> {
        let is_same = self.text(At::new(2)) == other.text(At::new(2))
            && self.imports() == other.imports()
            && self.has_same_code(other)
            && self.has_same_comments(other);
        if is_same { Ok(()) } else { Err(FAILED) }
    }

    fn text(self, at: At) -> &'a str {
        let token = self.file.lexed.tokens[at.index()];
        &self.source[token.start as usize..token.end as usize]
    }

    fn kind(self, at: At) -> Kind {
        self.file.lexed.tokens[at.index()].kind
    }

    fn is_import(self, declaration: Id) -> bool {
        self.kind(self.file.tree.first(declaration)) == Kind::Import
    }

    /// The names and paths of all imports, sorted and without repeated ones.
    fn imports(self) -> Vec<(&'a str, &'a str)> {
        let tree = &self.file.tree;
        let mut imports = Vec::new();
        for &declaration in tree.items(tree.declarations) {
            if let Node::Group { specs, .. } = tree.node(declaration)
                && self.is_import(declaration)
            {
                for &spec in tree.items(specs) {
                    if let Node::Import { name, path, .. } = tree.node(spec) {
                        let path = self.text(path);
                        let name = name.map_or("", |name| self.text(name));
                        imports.push((name, &path[1..path.len() - 1]));
                    }
                }
            }
        }
        imports.sort_unstable();
        imports.dedup();
        imports
    }

    fn has_same_code(self, other: Side) -> bool {
        let declarations = |side: Side| -> Vec<Id> {
            let tree = &side.file.tree;
            let all = tree.items(tree.declarations).iter().copied();
            all.filter(|id| !side.is_import(*id)).collect()
        };
        let (mut left, mut right) = (declarations(self), declarations(other));
        while let (Some(id), Some(other_id)) = (left.pop(), right.pop()) {
            let (id, other_id) = (self.bare(id), other.bare(other_id));
            let (node, other_node) = (self.file.tree.node(id), other.file.tree.node(other_id));
            if discriminant(&node) != discriminant(&other_node)
                || self.words(id) != other.words(other_id)
            {
                return false;
            }
            self.add_children(id, &mut left);
            other.add_children(other_id, &mut right);
            if left.len() != right.len() {
                return false;
            }
        }
        left.is_empty() && right.is_empty()
    }

    fn bare(self, id: Id) -> Id {
        self.file.tree.bare(id)
    }

    fn add_children(self, id: Id, out: &mut Vec<Id>) {
        let tree = &self.file.tree;
        let start = out.len();
        tree.children(id, out);
        if matches!(tree.node(id), Node::Labeled { .. }) {
            return;
        }
        let mut kept = start;
        for index in start..out.len() {
            let id = out[index];
            if !matches!(tree.node(id), Node::Empty { .. }) && !self.is_empty(id) {
                out[kept] = out[index];
                kept += 1;
            }
        }
        out.truncate(kept);
    }

    fn words(self, id: Id) -> Words<'a> {
        let first = self.file.tree.first(id);
        let has = |part: Option<Id>| usize::from(part.is_some());
        let text = |at| Some(Cow::Borrowed(self.text(at)));
        let mut words = Words::default();
        match self.file.tree.node(id) {
            Node::Name | Node::Unary(_) | Node::Type { assign: None, .. } => {
                words.texts[0] = text(first);
            }
            Node::Literal => {
                let literal = self.text(first);
                let kind = self.kind(first);
                let is_number = matches!(kind, Kind::Integer | Kind::Float | Kind::Imaginary);
                let number = is_number.then(|| canonical_number(literal)).flatten();
                words.texts[0] = Some(number.map_or(Cow::Borrowed(literal), Cow::Owned));
            }
            Node::Type { assign, .. } => words.texts = [text(first), assign.and_then(text), None],
            Node::Binary { operator, .. } | Node::Step { operator, .. } => {
                words.texts[0] = text(operator);
            }
            Node::Selector { name, .. } => words.texts[0] = text(name),
            Node::Assertion { asserted, .. } => words.counts[0] = has(asserted),
            Node::Slice { low, high, max, .. } => words.counts = [low, high, max].map(has),
            Node::Call { ellipsis, .. } => words.texts[0] = ellipsis.and_then(text),
            Node::Composite { of, .. } => words.counts[0] = has(of),
            Node::Array { length, .. } => words.counts[0] = has(length),
            Node::Signature {
                generics, results, ..
            } => {
                words.counts = [
                    has(generics),
                    has(results.filter(|id| !self.is_empty(*id))),
                    0,
                ]
            }
            Node::Channel {
                can_send,
                can_receive,
                ..
            } => words.counts = [can_send.into(), can_receive.into(), 0],
            Node::Field { names, tag, .. } => {
                words.texts[0] = tag.and_then(text);
                words.counts[0] = names.len();
            }
            Node::Labeled { .. } | Node::Group { .. } => words.texts[0] = text(first),
            Node::Assign { left, operator, .. } => {
                words.texts[0] = text(operator);
                words.counts[0] = left.len();
            }
            Node::Branch(label) => words.texts = [text(first), label.and_then(text), None],
            Node::If {
                setup, otherwise, ..
            } => words.counts = [has(setup), has(otherwise), 0],
            Node::Case { values, .. } => {
                words.texts[0] = text(first);
                words.counts[0] = values.len();
            }
            Node::Communication { statement, .. } => words.counts[0] = has(statement),
            Node::Switch { setup, tag, .. } => words.counts = [has(setup), has(tag), 0],
            Node::TypeSwitch { setup, .. } => words.counts[0] = has(setup),
            Node::For {
                setup,
                condition,
                step,
                ..
            } => words.counts = [setup, condition, step].map(has),
            Node::Range {
                key,
                value,
                operator,
                ..
            } => {
                words.texts[0] = operator.and_then(text);
                words.counts = [has(key), has(value), 0];
            }
            Node::Values { names, of, .. } => words.counts = [names.len(), has(of), 0],
            Node::Method {
                receiver,
                name,
                body,
                ..
            } => {
                words.texts[0] = text(name);
                words.counts = [has(receiver), has(body), 0];
            }
            _ => {}
        }
        words
    }

    fn is_empty(self, id: Id) -> bool {
        matches!(self.file.tree.node(id), Node::Parameters { fields, .. } if fields.is_empty())
    }
}
