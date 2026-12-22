use xfmt_layout::{Breaks, Group};

use super::{
    chain::is_link,
    head::Head,
    layout::{Layout, Level},
    node::{NONE, Node, Shape},
    parentheses::Gain,
    plan::Plan,
    token::Kind,
};

/// The kinds of expression that can stand to the left of `=`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    First,
    Later,
    Annotation,
}

impl Layout<'_> {
    /// Writes a whole unit, including the comments at its end.
    pub(super) fn statement(&mut self, head: Head, plan: Plan) {
        match plan {
            Plan::Words => self.words(0, self.tokens.len()),
            Plan::Expression(id) => {
                self.words(0, self.start(self.tree.get(id)));
                self.expression_statement(id);
            }
            Plan::Assign { targets, value } => self.assign(targets, value),
            Plan::Annotate {
                target,
                annotation,
                value,
            } => self.annotate(target, annotation, value),
            Plan::Augment { target, value } => {
                let node = self.tree.get(target);
                let operator = self.after(node);
                if is_breakable_target(node) {
                    self.assign_right_to_left(target, value, Target::First);
                } else {
                    self.expression(target);
                    self.spaced_token(operator);
                    self.doc.space();
                    self.value(value);
                }
            }
            Plan::Clause { first, second } => self.clause_statement(head, first, second),
            Plan::For { target, iterable } => {
                self.words(0, self.start(self.tree.get(target)));
                self.doc.space();
                self.loop_target(target);
                self.spaced_token(self.after(self.tree.get(target)));
                self.doc.space();
                self.unwrapped(iterable);
            }
            Plan::With { items, open } => self.with(items, open),
            Plan::From { names } => self.from_import(names as usize),
            Plan::Definition {
                types,
                open,
                items,
                returns,
            } => self.definition(head, types, open, items, returns),
            Plan::TypeAlias { value } => {
                self.words(0, self.start(self.tree.get(value)));
                self.doc.space();
                self.value(value);
            }
        }
        let last = self.tokens.len() - 1;
        if head.is_compound() && !matches!(plan, Plan::Words) {
            self.token(last);
        }
        self.end_of_line_comments_inside(self.tokens.len());
        self.comments_before(self.tokens.len());
    }

    fn words(&mut self, from: usize, to: usize) {
        for at in from..to {
            self.spaced_token(at);
        }
    }

    fn expression_statement(&mut self, id: u32) {
        let node = self.tree.get(id);
        if node.shape == Shape::Bare {
            self.parenthesized_items(node);
        } else if self.is_arithmetic(node) && !node.is_parenthesized() {
            self.optional_parentheses(id);
        } else {
            self.expression(id);
        }
    }

    fn is_arithmetic(&self, node: Node) -> bool {
        node.shape == Shape::Binary
            && self.operators_of(node).all(|kind| {
                !matches!(
                    kind,
                    Kind::And | Kind::Or | Kind::Compare | Kind::In | Kind::Is | Kind::Not
                )
            })
    }

    fn operators_of(&self, node: Node) -> impl Iterator<Item = Kind> + '_ {
        let mut next = node.child;
        std::iter::from_fn(move || {
            while next != NONE {
                let node = self.tree.get(next);
                next = node.next;
                if node.shape == Shape::Operator {
                    return Some(node.detail);
                }
            }
            None
        })
    }

    fn assign(&mut self, targets: u32, value: u32) {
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
    fn assign_right_to_left(&mut self, target: u32, value: u32, kind: Target) {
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

    fn annotate(&mut self, target: u32, annotation: u32, value: u32) {
        self.expression(target);
        self.token(self.after(self.tree.get(target)));
        self.doc.space();
        if value == NONE {
            return self.parentheses_if_useful(annotation, Some(self.tokens.len()));
        }
        self.assign_right_to_left(annotation, value, Target::Annotation);
    }

    /// Writes the right-hand side of an assignment or the value of a `return`.
    fn value(&mut self, id: u32) {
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

    /// Writes `for` targets, which lose any parentheses around them.
    fn loop_target(&mut self, id: u32) {
        let node = self.tree.get(id);
        let (open, close) = (node.first as usize, node.last as usize);
        let is_plain_tuple = node.shape == Shape::Tuple
            && node.child != NONE
            && !self.has_comment_between(open, close);
        if is_plain_tuple || node.shape == Shape::Bare {
            self.parenthesized_pair(node);
        } else {
            self.unwrapped(id);
        }
    }

    fn clause_statement(&mut self, head: Head, first: u32, second: u32) {
        let node = self.tree.get(first);
        self.words(0, self.start(node));
        self.doc.space();
        match head {
            Head::Raise => self.preserved_parentheses(first),
            Head::Return => self.value(first),
            Head::Del if node.shape == Shape::Bare && self.tree.get(node.child).next == NONE => {
                self.expression(node.child);
            }
            _ => self.unwrapped(first),
        }
        if second == NONE {
            return;
        }
        self.end_of_line_comments_inside(self.after(node));
        self.spaced_token(self.after(node));
        self.doc.space();
        match head {
            Head::Assert => self.eager_parentheses(second),
            Head::Raise => self.preserved_parentheses(second),
            Head::Except => self.expression(second),
            _ => self.optional_parentheses(second),
        }
    }

    fn with(&mut self, items: u32, open: u32) {
        let first = self.tree.get(items);
        let keyword = if open == NONE {
            self.start(self.tree.get(first.child))
        } else {
            open as usize
        };
        self.words(0, keyword);
        self.doc.space();
        let is_single = first.next == NONE
            && (open == NONE || self.kind(first.last as usize + 1) != Kind::Comma);
        let close = if open == NONE {
            NONE
        } else {
            self.tokens[open as usize].pair
        };
        let has_comments = open != NONE && self.has_comment_between(open as usize, close as usize);
        if is_single && !has_comments {
            if self.tree.get(first.child).next == NONE {
                return self.optional_parentheses(first.child);
            }
            let group = self.doc.open(Group::Optional);
            let breaks = Breaks::OnlyInside(group);
            self.doc.if_broken(b'(');
            self.doc.indent(breaks);
            self.doc.line(false, breaks);
            self.level = Level::Optional(group);
            self.with_item(first);
            self.level = Level::Statement;
            self.doc.dedent(breaks);
            self.doc.line(false, breaks);
            self.doc.if_broken(b')');
            return self.doc.close();
        }
        self.level = Level::Brackets;
        self.doc.open(Group::Fits);
        self.doc.if_broken(b'(');
        if open != NONE {
            self.end_of_line_comments(open as usize + 1);
        }
        self.doc.indent(Breaks::WithGroup);
        self.doc.line(false, Breaks::WithGroup);
        let mut id = items;
        while id != NONE {
            let item = self.tree.get(id);
            self.with_item(item);
            let comma = item.last as usize + 1;
            if item.next != NONE {
                self.token(comma);
                self.end_of_line_comments(comma + 1);
                self.doc.line(true, Breaks::WithGroup);
            } else {
                self.doc.if_broken(b',');
                if self.kind(comma) == Kind::Comma {
                    self.doc.break_parent();
                }
            }
            id = item.next;
        }
        if open != NONE {
            self.closing_comments(close as usize);
        }
        self.doc.dedent(Breaks::WithGroup);
        self.doc.line(false, Breaks::WithGroup);
        self.doc.if_broken(b')');
        self.level = Level::Statement;
        self.doc.close();
    }

    fn with_item(&mut self, item: Node) {
        let value = self.tree.get(item.child);
        let level = self.level;
        if value.next != NONE && matches!(level, Level::Optional(_)) {
            self.required_or_bare(item.child);
        } else if self.gain(item.child) == Gain::LineBreaks
            && value.is_parenthesized()
            && !self.needs_its_parentheses(value)
        {
            self.parenthesized(item.child, Group::Fits, None);
        } else {
            self.optional_parentheses(item.child);
        }
        if value.next != NONE {
            self.spaced_token(self.after(value));
            self.doc.space();
            self.expression(value.next);
        }
    }

    fn required_or_bare(&mut self, id: u32) {
        if self.gain(id) == Gain::Required {
            self.expression(id);
        } else {
            self.bare(id);
        }
    }

    fn from_import(&mut self, names: usize) {
        let is_wrapped = self.kind(names - 1) == Kind::OpenParen;
        self.words(0, names - usize::from(is_wrapped));
        self.doc.space();
        let end = if is_wrapped {
            self.tokens[names - 1].pair as usize
        } else {
            self.tokens.len()
        };
        self.level = Level::Brackets;
        self.doc.open(Group::Fits);
        self.doc.if_broken(b'(');
        if is_wrapped {
            self.end_of_line_comments(names);
        }
        self.doc.indent(Breaks::WithGroup);
        self.doc.line(false, Breaks::WithGroup);
        for at in names..end {
            if self.kind(at) != Kind::Comma {
                if self.kind(at) == Kind::As || self.kind(at - 1) == Kind::As {
                    self.doc.space();
                }
                self.token(at);
            } else if at + 1 < end {
                self.token(at);
                self.end_of_line_comments(at + 1);
                self.doc.line(true, Breaks::WithGroup);
            } else {
                self.doc.break_parent();
            }
        }
        self.doc.if_broken(b',');
        if is_wrapped {
            self.closing_comments(end);
        }
        self.doc.dedent(Breaks::WithGroup);
        self.doc.line(false, Breaks::WithGroup);
        self.doc.if_broken(b')');
        self.level = Level::Statement;
        self.doc.close();
    }

    fn definition(&mut self, head: Head, types: u32, open: u32, items: u32, returns: u32) {
        let end = [types, open, self.tokens.len() as u32 - 1]
            .into_iter()
            .find(|&at| at != NONE)
            .unwrap_or(0);
        self.words(0, end as usize);
        if types != NONE {
            let close = self.tokens[types as usize].pair as usize;
            self.words(types as usize, close + 1);
        }
        if open == NONE {
            return;
        }
        let (open, close) = (open as usize, self.tokens[open as usize].pair as usize);
        if head == Head::Class {
            if items != NONE || self.has_comment_between(open, close) {
                self.arguments(items, close);
            }
            return;
        }
        self.doc.open(Group::Fits);
        if items == NONE {
            self.empty_brackets(open, close);
        } else {
            self.token(open);
            let is_sole = self.tree.get(items).next == NONE;
            self.inside(open, close, |layout| {
                if is_sole {
                    return layout.items(items);
                }
                layout.doc.open(Group::Fits);
                layout.items(items);
                layout.doc.close();
            });
        }
        if returns != NONE {
            self.spaced_token(close + 1);
            self.doc.space();
            self.returns(returns, items == NONE);
        }
        self.doc.close();
    }

    fn returns(&mut self, id: u32, has_no_parameters: bool) {
        let node = self.tree.get(id);
        if node.shape == Shape::Bare {
            return self.parenthesized_items(node);
        }
        if has_no_parameters {
            return self.eager_parentheses(id);
        }
        if node.shape == Shape::Binary {
            self.optional_parentheses(id);
        } else if node.is_parenthesized() && !is_link(node.shape) {
            self.required_or_bare(id);
        } else {
            self.bare(id);
        }
    }
}

fn is_breakable_target(node: Node) -> bool {
    matches!(
        node.shape,
        Shape::Bare | Shape::Tuple | Shape::List | Shape::Subscript | Shape::Call
    ) && !node.is_parenthesized()
}
