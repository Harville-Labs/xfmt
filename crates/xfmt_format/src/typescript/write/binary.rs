use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node},
        token::Kind as Token,
    },
    Writer,
    parentheses::should_flatten,
};

/// One operand of a chain of operators, with the operator before it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Operand {
    /// The binary expression whose right side this is.
    parent: u32,
    id: u32,
    operator: Token,
}

impl Writer<'_> {
    pub(super) fn binary(&mut self, id: u32, node: &Node) {
        let parent = self.ancestor(0);
        let parent_kind = parent.map(|(_, parent)| parent.kind);
        let is_condition = parent.is_some_and(|(_, parent)| match parent.kind {
            Kind::If | Kind::While | Kind::Switch => parent.a == id,
            Kind::DoWhile => parent.b == id,
            _ => false,
        });
        if is_condition {
            return self.operands(id, node, true, 0);
        }
        let is_wrapped = parent.is_some_and(|(_, parent)| match parent.kind {
            Kind::Unary => true,
            Kind::Call | Kind::Member | Kind::Tagged => parent.a == id,
            _ => false,
        });
        if is_wrapped {
            self.group(Group::Fits, |w| {
                w.bracketed(When::ALWAYS, |w| {
                    w.operands(id, node, false, 0);
                    w.trailing_last(node.end, w.closing_parenthesis(node));
                });
            });
            return;
        }
        let grandparent_kind = self.ancestor(1).map(|(_, node)| node.kind);
        let stays = match parent_kind {
            Some(Kind::Return | Kind::Throw | Kind::Template) => true,
            Some(Kind::JsxExpression) => grandparent_kind == Some(Kind::Attribute),
            Some(Kind::ArrowFunction) => true,
            Some(Kind::For) => true,
            None => self.is_alone && node.op != Token::BitOr,
            Some(Kind::Conditional) => !matches!(
                grandparent_kind,
                Some(Kind::Return | Kind::Throw | Kind::Call | Kind::New)
            ),
            _ => false,
        };
        let is_assigned = parent.is_some_and(|(_, parent)| match parent.kind {
            Kind::Assignment | Kind::Property => parent.b == id,
            Kind::Declarator | Kind::Field => parent.c == id,
            _ => false,
        });
        let is_inlined = self.is_inlined_logical(node);
        let is_chain = self
            .tree
            .nodes
            .get(node.a as usize)
            .is_some_and(|left| left.kind == Kind::Binary && should_flatten(node.op, left.op));
        if stays || is_inlined && !is_chain || !is_inlined && is_assigned {
            self.group(Group::Fits, |w| w.operands(id, node, false, 0));
            return;
        }
        if self.is(node.b, Kind::Element) {
            self.group(Group::Fits, |w| {
                let chain = w.doc.open(Group::Fits);
                w.operands(id, node, false, 2);
                w.doc.close();
                let when = When::group(chain, super::super::layout::BROKEN);
                w.doc.indent(when);
                w.path.push(id);
                w.word(" ");
                w.token(node.op);
                w.word(" ");
                w.node(node.b);
                w.path.pop();
                w.doc.dedent(when);
            });
            return;
        }
        self.group(Group::Fits, |w| w.operands(id, node, false, 1));
    }

    /// Whether the right side of a logical operator keeps to the line of the operator.
    pub(super) fn is_inlined_logical(&self, node: &Node) -> bool {
        let right = self.tree.get(node.b);
        node.op.is_logical()
            && match right.kind {
                Kind::Object | Kind::Array => right.a != NONE,
                Kind::Element => true,
                _ => false,
            }
    }

    fn collect(&mut self, id: u32, node: &Node) {
        let first = self.operands.len();
        let (mut at, mut current) = (id, *node);
        loop {
            self.operands.push(Operand {
                parent: at,
                id: current.b,
                operator: current.op,
            });
            let left = self.get(current.a);
            if left.kind != Kind::Binary || !should_flatten(current.op, left.op) {
                self.operands.push(Operand {
                    parent: at,
                    id: current.a,
                    operator: Token::End,
                });
                break;
            }
            (at, current) = (current.a, *left);
        }
        self.operands[first..].reverse();
    }

    /// Writes a chain of operators. `mode` 1 indents all lines but the first, and 2 does too but
    /// leaves out the last operand.
    fn operands(&mut self, id: u32, node: &Node, is_condition: bool, mode: u8) {
        let first = self.operands.len();
        self.collect(id, node);
        if mode == 2 {
            self.operands.pop();
        }
        let mut previous_end = node.start;
        for index in first..self.operands.len() {
            let operand = self.operands[index];
            let parent = self.get(operand.parent);
            let child = self.get(operand.id);
            if operand.parent != id {
                self.path.push(operand.parent);
            }
            if index == first {
                self.group(Group::Fits, |w| w.node(operand.id));
                if mode > 0 {
                    self.doc.indent(When::ALWAYS);
                }
            } else {
                self.operand(&operand, parent, previous_end, is_condition);
            }
            previous_end = child.end;
            if operand.parent != id {
                self.path.pop();
            }
        }
        self.operands.truncate(first);
        if mode > 0 {
            self.doc.dedent(When::ALWAYS);
        }
    }

    fn operand(&mut self, operand: &Operand, parent: &Node, previous_end: u32, is_condition: bool) {
        let right = self.get(operand.id);
        let operator = operand.operator;
        let mut from = previous_end;
        if self.has_comment_before(right.start) {
            let at = self.find_after(previous_end, operator.text().as_bytes());
            if !self.has_line_ending_comment(at) {
                self.trailing_last(previous_end, at);
                from = at;
            }
        }
        let is_logical = operator.is_logical();
        let same_kind = |id: u32| {
            let node = self.tree.get(id);
            node.kind == Kind::Binary && node.op.is_logical() == is_logical
        };
        let is_parent_same = self
            .path
            .iter()
            .rev()
            .find(|&&at| at != operand.parent)
            .is_some_and(|&at| same_kind(at));
        let is_grouped = !(is_condition && is_logical)
            && !is_parent_same
            && !same_kind(parent.a)
            && !same_kind(operand.id);
        if self.has_comment_before(right.start) && self.ends_line_with_block(right.start) {
            self.leftovers(right.start);
        }
        self.word(" ");
        if is_grouped {
            self.doc.open(Group::Fits);
        }
        self.token(operator);
        if self.has_comment_before(right.start) {
            self.trailing(from, right.start);
        }
        if self.is_inlined_logical(parent) {
            self.word(" ");
        } else {
            self.doc.line(true, When::ALWAYS);
        }
        self.right_side(operand, right);
        if is_grouped {
            self.doc.close();
        }
    }

    /// Whether the only comment before `position` is a block that ends its line.
    fn ends_line_with_block(&self, position: u32) -> bool {
        let mut comments = self.comments_until(position);
        let first = comments.next();
        comments.next().is_none()
            && first.is_some_and(|comment| {
                comment.is_block
                    && !self.starts_line(comment.start)
                    && self.has_newline(comment.end, position)
            })
    }

    /// Writes a right side. `a && (b && c)` means the same as `a && b && c`, so it is one chain.
    fn right_side(&mut self, operand: &Operand, right: &Node) {
        let is_same = right.kind == Kind::Binary
            && right.op == operand.operator
            && operand.operator.is_logical();
        if is_same && !self.has_comment_before(right.start) {
            self.operands(operand.id, right, false, 0);
        } else {
            self.node(operand.id);
        }
    }
}
