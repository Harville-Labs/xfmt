use xfmt_layout::Group;

use super::{
    layout::Layout,
    node::{NONE, Node, Shape},
    parentheses::Gain,
    token::Kind,
};

/// The kinds of expression that can stand to the left of `=`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    First,
    Later,
    Annotation,
}

impl Layout<'_> {
    pub(super) fn assign(&mut self, targets: u32, value: u32) {
        let mut id = targets;
        loop {
            let node = self.tree.get(id);
            let is_first = id == targets;
            if node.next == NONE && (!is_first || is_breakable_target(node)) {
                return self.assign_right_to_left(
                    id,
                    value,
                    if is_first {
                        Target::First
                    } else {
                        Target::Later
                    },
                );
            }
            if is_first {
                self.target(id);
            } else {
                self.later_target(id);
            }
            self.spaced_token(self.after(node));
            self.doc.space();
            if node.next == NONE {
                return self.value(value);
            }
            id = node.next;
        }
    }

    /// Writes a target after the first, which may gain parentheses.
    fn later_target(&mut self, id: u32) {
        let node = self.tree.get(id);
        let value = self.tree.get(node.child.min(id));
        let breaks_inside = node.shape != Shape::Name
            && (node.shape != Shape::Attribute
                || value.is_parenthesized()
                || !matches!(value.shape, Shape::Name | Shape::Attribute));
        if node.shape == Shape::Bare || breaks_inside || self.needs_its_parentheses(node) {
            self.unwrapped(id);
        } else {
            self.parenthesized(id, Group::Fits, None);
        }
    }

    fn target(&mut self, id: u32) {
        let node = self.tree.get(id);
        if node.shape == Shape::Bare {
            self.parenthesized_items(node);
        } else {
            self.expression(id);
        }
    }

    /// Writes a target that can break, and a value that should be given its own line first.
    pub(super) fn assign_right_to_left(&mut self, target: u32, value: u32, kind: Target) {
        let node = self.tree.get(target);
        let operator = self.after(node);
        let right = self.tree.get(value);
        let moves = self.gain(value) == Gain::OwnLine
            && !self.keeps_parentheses(
                value,
                right.shape != Shape::Attribute
                    && (kind != Target::Annotation || is_breakable_target(node)),
            )
            && !matches!(right.shape, Shape::Bare | Shape::Yield);
        let write_target = match kind {
            Target::First => Self::target,
            Target::Later => Self::later_target,
            Target::Annotation => Self::annotation,
        };
        if !moves {
            write_target(self, target);
            self.spaced_token(operator);
            self.doc.space();
            return self.value(value);
        }
        self.doc.open(Group::Assignment);
        write_target(self, target);
        self.spaced_token(operator);
        self.doc.space();
        if self.keeps_parentheses(value, false) {
            self.parenthesized(value, Group::BestFit, None);
        } else {
            self.value(value);
        }
        self.doc.close();
    }

    fn annotation(&mut self, id: u32) {
        if self.gain(id) == Gain::LineBreaks {
            self.optional_parentheses(id);
        } else {
            self.required_or_bare(id);
        }
    }

    pub(super) fn annotate(&mut self, target: u32, annotation: u32, value: u32) {
        self.expression(target);
        self.token(self.after(self.tree.get(target)));
        self.doc.space();
        if value == NONE {
            return self.parentheses_if_useful(annotation, Some(self.tokens.len()));
        }
        self.assign_right_to_left(annotation, value, Target::Annotation);
    }

    /// Writes the right-hand side of an assignment or the value of a `return`.
    pub(super) fn value(&mut self, id: u32) {
        let node = self.tree.get(id);
        let is_return = node.first > 0 && self.kind(self.start(node) - 1) == Kind::Keyword;
        match node.shape {
            Shape::Bare if is_return => self.parenthesized_pair(node),
            Shape::Bare => self.parenthesized_items(node),
            Shape::Yield if is_return => self.expression(id),
            Shape::Yield if !self.has_comment_before(self.after(node)) => {
                self.yielded_value(id, node);
            }
            _ => {
                let end = self.tokens.len();
                self.parentheses_if_useful(id, Some(end));
            }
        }
    }

    fn yielded_value(&mut self, id: u32, node: Node) {
        if node.child != NONE && self.gain(node.child) == Gain::LineBreaks {
            self.parenthesized(id, Group::Fits, None);
        } else {
            self.bare(id);
        }
    }

    pub(super) fn unwrapped(&mut self, id: u32) {
        let node = self.tree.get(id);
        if node.shape == Shape::Bare {
            self.parenthesized_items(node);
        } else {
            self.optional_parentheses(id);
        }
    }
}

pub(super) fn is_breakable_target(node: Node) -> bool {
    matches!(
        node.shape,
        Shape::Bare | Shape::Tuple | Shape::List | Shape::Subscript | Shape::Call
    ) && !node.is_parenthesized()
}
