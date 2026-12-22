use xfmt_layout::{Breaks, Group};

use super::{
    chain::is_link,
    layout::{Layout, Level},
    node::{NONE, Node, Shape},
    parse::Precedence,
    token::Kind,
};

/// What an expression gains from parentheses when it does not fit on its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gain {
    /// It can then break at its operators or method calls.
    LineBreaks,
    /// It only moves to a line of its own.
    OwnLine,
    /// Nothing: its own brackets already let it break.
    Nothing,
    /// They are part of the syntax here.
    Required,
}

/// How loosely an expression's outermost operator binds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    None,
    Attribute,
    Power,
    Multiplicative,
    Additive,
    Shift,
    BitwiseAnd,
    BitwiseXor,
    BitwiseOr,
    Compare,
    String,
    Boolean,
    Conditional,
}

impl Rank {
    fn of(precedence: Precedence) -> Self {
        match precedence {
            Precedence::Or | Precedence::And => Self::Boolean,
            Precedence::Compare => Self::Compare,
            Precedence::BitwiseOr => Self::BitwiseOr,
            Precedence::BitwiseXor => Self::BitwiseXor,
            Precedence::BitwiseAnd => Self::BitwiseAnd,
            Precedence::Shift => Self::Shift,
            Precedence::Additive => Self::Additive,
            Precedence::Multiplicative => Self::Multiplicative,
            Precedence::Power => Self::Power,
        }
    }
}

struct Splits {
    loosest: Rank,
    count: usize,
    has_brackets: bool,
    /// `NONE` when the expression starts with a keyword or a unary operator.
    first: Option<u32>,
    last: u32,
}

impl Splits {
    fn add(&mut self, rank: Rank, count: usize) {
        match self.loosest.cmp(&rank) {
            std::cmp::Ordering::Less => {
                self.loosest = rank;
                self.count = count;
            }
            std::cmp::Ordering::Equal => self.count += count,
            std::cmp::Ordering::Greater => {}
        }
    }
}

impl Layout<'_> {
    /// Writes an expression whose parentheses are redundant, adding them only where they help
    /// it fit.
    pub(super) fn optional_parentheses(&mut self, id: u32) {
        self.parentheses_if_useful(id, None);
    }

    /// Like `optional_parentheses`. A trailing comment at `end` may move inside them.
    pub(super) fn parentheses_if_useful(&mut self, id: u32, end: Option<usize>) {
        let node = self.tree.get(id);
        let gain = self.gain(id);
        let keeps = if end.is_some() {
            self.keeps_parentheses(id, false)
        } else {
            self.needs_its_parentheses(node)
        };
        if keeps {
            return self.expression(id);
        }
        match gain {
            _ if node.shape == Shape::Lambda && self.level != Level::Brackets => {
                self.parenthesized(id, Group::Optional, None);
            }
            Gain::Required if node.is_parenthesized() => self.expression(id),
            Gain::Required => self.parenthesized(id, Group::Fits, None),
            _ if self.level == Level::Brackets => self.bare(id),
            Gain::LineBreaks if self.breaks_well_inside(id) => {
                self.parenthesized(id, Group::Optional, None);
            }
            Gain::LineBreaks => self.parenthesized(id, Group::Fits, None),
            Gain::OwnLine => {
                let end = end.filter(|_| !is_link(node.shape));
                self.parenthesized(id, Group::BestFit, end);
            }
            Gain::Nothing => self.bare(id),
        }
    }

    /// Like `optional_parentheses`, but gives a long name or string its own line even when it
    /// would still be too long there.
    pub(super) fn eager_parentheses(&mut self, id: u32) {
        let node = self.tree.get(id);
        if self.needs_its_parentheses(node) {
            return self.expression(id);
        }
        match self.gain(id) {
            Gain::Required if node.is_parenthesized() => self.expression(id),
            Gain::LineBreaks | Gain::OwnLine | Gain::Required
                if self.breaks_well_inside(id) =>
            {
                self.parenthesized(id, Group::Optional, None);
            }
            Gain::LineBreaks | Gain::OwnLine | Gain::Required => {
                self.parenthesized(id, Group::Fits, None);
            }
            Gain::Nothing => self.bare(id),
        }
    }

    /// Keeps parentheses that are there, and adds them where the expression has to break.
    pub(super) fn preserved_parentheses(&mut self, id: u32) {
        let node = self.tree.get(id);
        if node.is_parenthesized() {
            return self.expression(id);
        }
        if node.shape == Shape::Bare {
            return self.parenthesized_items(node);
        }
        match self.gain(id) {
            _ if self.level == Level::Brackets => self.bare(id),
            Gain::LineBreaks => self.optional_parentheses(id),
            _ => self.bare(id),
        }
    }

    /// Drops parentheses unless the syntax needs them, as after `await`.
    pub(super) fn required_parentheses(&mut self, id: u32) {
        let node = self.tree.get(id);
        let binds_tighter = is_link(node.shape)
            || matches!(
                node.shape,
                Shape::Name
                    | Shape::Number
                    | Shape::Constant
                    | Shape::Tuple
                    | Shape::List
                    | Shape::Set
                    | Shape::Dict
                    | Shape::Generator
            )
            || node.shape == Shape::String && node.first == node.last;
        if binds_tighter && !self.needs_its_parentheses(node) {
            self.bare(id);
        } else {
            self.expression(id);
        }
    }

    /// Whether comments hold an assigned value's parentheses in place. A comment after a short
    /// value can move, and one after a call can when the target is what breaks.
    pub(super) fn keeps_parentheses(&self, id: u32, target_breaks: bool) -> bool {
        let node = self.tree.get(id);
        if !self.needs_its_parentheses(node) {
            return false;
        }
        let close = self.tokens[node.paren as usize].pair as usize;
        self.gain(id) != Gain::OwnLine
            || is_link(node.shape) && !target_breaks
            || self.has_comment_between(node.paren as usize, node.first as usize)
            || self.has_own_line_comment_between(node.last as usize, close)
    }

    pub(super) fn needs_its_parentheses(&self, node: Node) -> bool {
        if !node.is_parenthesized() {
            return false;
        }
        let close = self.tokens[node.paren as usize].pair as usize;
        self.has_comment_between(node.paren as usize, node.first as usize)
            || self.has_comment_between(node.last as usize, close)
    }

    pub(super) fn parenthesized(&mut self, id: u32, group: Group, comments_to: Option<usize>) {
        let outer = self.level;
        let group_id = self.doc.open(match (group, outer) {
            (Group::Fits, Level::Optional(outer) | Level::Inside(outer)) => {
                Group::Independent(outer)
            }
            (Group::Optional, Level::Optional(outer) | Level::Inside(outer)) => {
                Group::OptionalInside(outer)
            }
            _ => group,
        });
        let breaks = Breaks::OnlyInside(group_id);
        self.level = if group == Group::Fits {
            Level::Brackets
        } else {
            Level::Optional(group_id)
        };
        self.doc.if_broken(b'(');
        self.end_of_line_comments(self.start(self.tree.get(id)));
        self.doc.indent(breaks);
        self.doc.line(false, breaks);
        self.bare(id);
        let node = self.tree.get(id);
        if node.is_parenthesized() && (group != Group::BestFit || !is_link(node.shape)) {
            self.end_of_line_comments_inside(self.after(node) - 1);
        }
        if let Some(end) = comments_to {
            self.end_of_line_comments_inside(end);
        }
        self.doc.dedent(breaks);
        self.doc.line(false, breaks);
        self.doc.if_broken(b')');
        self.level = outer;
        self.doc.close();
    }

    /// Writes a tuple without brackets, adding them when it has to break.
    pub(super) fn parenthesized_items(&mut self, node: Node) {
        let single = self.tree.get(node.child);
        let outer = std::mem::replace(&mut self.level, Level::Brackets);
        if single.next == NONE {
            self.doc.byte(b'(');
            self.doc.open(Group::Fits);
            self.doc.indent(Breaks::WithGroup);
            self.doc.line(false, Breaks::WithGroup);
            self.expression(node.child);
            self.token(self.after(single));
            self.doc.dedent(Breaks::WithGroup);
            self.doc.line(false, Breaks::WithGroup);
            self.doc.byte(b')');
        } else {
            self.doc.open(Group::Fits);
            self.doc.if_broken(b'(');
            self.doc.indent(Breaks::WithGroup);
            self.doc.line(false, Breaks::WithGroup);
            self.items(node.child);
            self.doc.dedent(Breaks::WithGroup);
            self.doc.line(false, Breaks::WithGroup);
            self.doc.if_broken(b')');
        }
        self.level = outer;
        self.doc.close();
    }

    /// Writes a tuple whose brackets, if it has two items, break before parentheses are added.
    pub(super) fn parenthesized_pair(&mut self, node: Node) {
        let second = self.tree.get(node.child).next;
        if second == NONE || self.tree.get(second).next != NONE {
            return self.parenthesized_items(node);
        }
        let group = self.doc.open(Group::Optional);
        let breaks = Breaks::OnlyInside(group);
        self.doc.if_broken(b'(');
        self.doc.indent(breaks);
        self.doc.line(false, breaks);
        self.level = Level::Optional(group);
        let first = self.tree.get(node.child);
        let comma = self.after(first);
        self.expression(node.child);
        self.token(comma);
        self.end_of_line_comments(comma + 1);
        self.line(true);
        self.expression(first.next);
        let last = self.after(self.tree.get(first.next));
        self.doc.if_broken(b',');
        if self.kind(last) == Kind::Comma {
            self.doc.break_parent();
        }
        self.level = Level::Statement;
        self.doc.dedent(breaks);
        self.doc.line(false, breaks);
        self.doc.if_broken(b')');
        self.doc.close();
    }

    pub(super) fn lambda_body(&mut self, id: u32) {
        let outer = self.level;
        self.level = match outer {
            Level::Optional(group) | Level::Inside(group) => Level::Inside(group),
            Level::Statement | Level::Brackets => Level::Statement,
        };
        let node = self.tree.get(id);
        let has_brackets = matches!(node.shape, Shape::Call | Shape::Subscript)
            && !self.is_long_chain(id);
        if self.needs_its_parentheses(node) || node.shape == Shape::Yield {
            self.expression(id);
        } else if has_brackets {
            self.parenthesized(id, Group::Optional, None);
        } else if is_bracketed(node.shape) || node.shape == Shape::Lambda {
            self.bare(id);
        } else {
            self.parenthesized(id, Group::Fits, None);
        }
        self.level = outer;
    }

    /// Whether an expression is a multiline string, an operator and something in brackets. It
    /// can never fit on a line, so parentheses would not help.
    fn starts_with_long_string(&self, node: Node) -> bool {
        let left = self.tree.get(node.child);
        let operator = self.tree.get(left.next);
        let right = self.tree.get(operator.next);
        let has_brackets = right.is_parenthesized()
            || is_bracketed(right.shape)
            || matches!(right.shape, Shape::Call | Shape::Subscript);
        self.is_multiline_string(left)
            && !left.is_parenthesized()
            && right.next == NONE
            && has_brackets
            && !self.has_comment_between(left.first as usize, right.first as usize)
    }

    pub(super) fn gain(&self, id: u32) -> Gain {
        let node = self.tree.get(id);
        match node.shape {
            Shape::Name | Shape::Number | Shape::Constant => Gain::OwnLine,
            Shape::String if node.first != node.last => Gain::LineBreaks,
            Shape::String if self.is_multiline_string(node) => Gain::Nothing,
            Shape::String => Gain::OwnLine,
            Shape::Binary if self.starts_with_long_string(node) => Gain::Nothing,
            Shape::Binary | Shape::Conditional | Shape::Walrus => Gain::LineBreaks,
            Shape::Call | Shape::Subscript | Shape::Attribute => {
                if self.is_long_chain(id) {
                    return Gain::LineBreaks;
                }
                let mut value = node;
                while is_link(value.shape) {
                    let inner = self.tree.get(value.child);
                    if inner.is_parenthesized() {
                        return Gain::Nothing;
                    }
                    if !is_link(inner.shape) {
                        return self.gain(value.child);
                    }
                    value = inner;
                }
                Gain::Nothing
            }
            Shape::Unary | Shape::Not | Shape::Await => {
                let operand = self.tree.get(node.child);
                if operand.is_parenthesized() {
                    Gain::Nothing
                } else {
                    self.gain(node.child)
                }
            }
            Shape::Yield => Gain::Required,
            _ => Gain::Nothing,
        }
    }

    /// Whether an expression that is too long can break inside its own brackets and still read
    /// well, so that it needs no parentheses.
    pub(super) fn breaks_well_inside(&self, id: u32) -> bool {
        let mut splits = Splits {
            loosest: Rank::None,
            count: 0,
            has_brackets: false,
            first: None,
            last: id,
        };
        self.find_splits(id, &mut splits);
        if !splits.has_brackets || splits.count > 1 {
            return false;
        }
        if splits.loosest <= Rank::Attribute {
            return true;
        }
        let ends_in_brackets = |id: u32| id != NONE && self.has_contents_in_brackets(id);
        ends_in_brackets(splits.last) || splits.first.is_some_and(ends_in_brackets)
    }

    fn visit(&self, id: u32, splits: &mut Splits) {
        splits.last = id;
        if self.tree.get(id).is_parenthesized() {
            splits.has_brackets = true;
        } else {
            self.find_splits(id, splits);
        }
        splits.first.get_or_insert(id);
    }

    fn find_splits(&self, id: u32, splits: &mut Splits) {
        let node = self.tree.get(id);
        match node.shape {
            Shape::Binary => {
                for (index, child) in self.tree.children(id).enumerate() {
                    if index % 2 == 0 {
                        self.visit(child, splits);
                    } else if let Some(precedence) = Precedence::of(self.tree.get(child).detail) {
                        splits.add(Rank::of(precedence), 1);
                    }
                }
            }
            Shape::Conditional => {
                splits.add(Rank::Conditional, 2);
                self.visit_children(id, splits);
            }
            Shape::String if node.first != node.last => splits.add(Rank::String, 1),
            Shape::Call | Shape::Subscript | Shape::Attribute => {
                let mut link = id;
                loop {
                    let node = self.tree.get(link);
                    let value = self.tree.get(node.child);
                    let has_brackets = value.is_parenthesized()
                        || matches!(value.shape, Shape::Call | Shape::Subscript)
                        || is_bracketed(value.shape);
                    if node.shape != Shape::Attribute {
                        splits.has_brackets = true;
                    } else if has_brackets {
                        splits.add(Rank::Attribute, 1);
                    }
                    link = node.child;
                    if value.is_parenthesized() || !is_link(value.shape) {
                        break;
                    }
                }
                self.visit(link, splits);
                splits.last = id;
            }
            Shape::Unary | Shape::Not | Shape::Await | Shape::Yield => {
                splits.first.get_or_insert(NONE);
                self.visit_children(id, splits);
            }
            Shape::Star | Shape::DoubleStar => {
                splits.first.get_or_insert(NONE);
                self.visit_children(id, splits);
            }
            Shape::Walrus => self.visit_children(id, splits),
            shape if is_bracketed(shape) => splits.has_brackets = true,
            _ => {}
        }
    }

    fn visit_children(&self, id: u32, splits: &mut Splits) {
        for child in self.tree.children(id) {
            if self.tree.get(child).shape != Shape::Parameter {
                self.visit(child, splits);
            }
        }
    }

    fn has_contents_in_brackets(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        if node.shape == Shape::Subscript {
            return false;
        }
        if node.is_parenthesized() {
            return true;
        }
        match node.shape {
            Shape::Call => self.tree.get(node.child).next != NONE,
            Shape::Generator => true,
            shape => is_bracketed(shape) && node.child != NONE,
        }
    }
}

fn is_bracketed(shape: Shape) -> bool {
    matches!(
        shape,
        Shape::Tuple | Shape::List | Shape::Set | Shape::Dict | Shape::Generator
    )
}
