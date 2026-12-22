use xfmt_layout::{Breaks, Group};

use super::{
    layout::{Layout, Level},
    node::{NONE, Node, Shape},
    precedence::Precedence,
    token::Kind,
};

impl Layout<'_> {
    /// Writes an expression, keeping one pair of any parentheses around it.
    pub(super) fn expression(&mut self, id: u32) {
        let node = self.tree.get(id);
        if !node.is_parenthesized() {
            return self.bare(id);
        }
        let open = node.paren as usize;
        self.brackets(open, self.tokens[open].pair as usize, |layout| {
            layout.bare(id);
        });
    }

    /// Writes an expression without the parentheses around it.
    pub(super) fn bare(&mut self, id: u32) {
        let node = self.tree.get(id);
        if node.shape != Shape::Generator {
            self.comments_before(node.first as usize);
        }
        match node.shape {
            Shape::Name | Shape::Number | Shape::Constant | Shape::Marker => {
                self.token(node.first as usize);
            }
            Shape::String => self.strings(node),
            Shape::Binary => self.binary(id),
            Shape::Conditional => {
                let opened = self.open_operands();
                self.conditional(node);
                self.close_if(opened);
            }
            Shape::Lambda => self.lambda(node),
            Shape::Call | Shape::Subscript | Shape::Attribute => self.chain(id),
            Shape::Tuple => self.tuple(node),
            Shape::Bare => self.bare_tuple(node),
            Shape::List | Shape::Set | Shape::Dict => self.collection(node),
            Shape::Generator => self.generator(node),
            Shape::Item => self.item(node),
            Shape::Clause => self.clause(node),
            Shape::Await => {
                self.token(node.first as usize);
                self.doc.space();
                self.required_parentheses(node.child);
            }
            Shape::Unary | Shape::Not => self.unary(node),
            Shape::Yield => self.yielded(node),
            Shape::Operator
            | Shape::Keyword
            | Shape::Parameter
            | Shape::Star
            | Shape::DoubleStar
            | Shape::Walrus
            | Shape::Slice => self.pieces(node),
        }
    }

    /// Writes a node's own tokens in order, with each child in its place.
    fn pieces(&mut self, node: Node) {
        let mut at = node.first as usize;
        let mut child = node.child;
        while at <= node.last as usize {
            if child != NONE {
                let inner = self.tree.get(child);
                if at == self.start(inner) {
                    if at > node.first as usize && self.tokens[at].space {
                        self.space_or_comment_line(at);
                    }
                    self.expression(child);
                    at = self.after(inner);
                    child = inner.next;
                    continue;
                }
            }
            if at > node.first as usize && self.tokens[at].space {
                self.doc.space();
            }
            self.token(at);
            at += 1;
        }
    }

    /// Writes a space, or a line break when comments come before the next token.
    pub(super) fn space_or_comment_line(&mut self, at: usize) {
        if self.has_comment_before(at) && !self.is_unbreakable() {
            self.end_of_line_comments(at);
            self.doc.hard_line();
        } else {
            self.doc.space();
        }
    }

    fn unary(&mut self, node: Node) {
        self.token(node.first as usize);
        let child = self.tree.get(node.child);
        if node.shape == Shape::Not {
            self.space_or_comment_line(self.start(child));
        }
        let is_power =
            node.shape == Shape::Unary && child.shape == Shape::Binary && !child.is_parenthesized();
        if is_power {
            self.open_brackets();
            self.doc.byte(b'(');
            let outer = std::mem::replace(&mut self.level, Level::Brackets);
            self.doc.indent(Breaks::WithGroup);
            self.doc.line(false, Breaks::WithGroup);
            self.bare(node.child);
            self.doc.dedent(Breaks::WithGroup);
            self.doc.line(false, Breaks::WithGroup);
            self.level = outer;
            self.doc.byte(b')');
            self.doc.close();
        } else {
            self.expression(node.child);
        }
    }

    fn yielded(&mut self, node: Node) {
        self.token(node.first as usize);
        if self.kind(node.first as usize + 1) == Kind::From {
            self.spaced_token(node.first as usize + 1);
        }
        if node.child != NONE {
            self.doc.space();
            self.preserved_parentheses(node.child);
        }
    }

    fn conditional(&mut self, node: Node) {
        let mut node = node;
        loop {
            let condition = self.tree.get(node.child).next;
            let otherwise = self.tree.get(condition).next;
            self.expression(node.child);
            for (keyword, operand) in [
                (self.after(self.tree.get(node.child)), condition),
                (self.after(self.tree.get(condition)), otherwise),
            ] {
                self.end_of_line_comments(keyword);
                self.line(true);
                self.comments_before(self.start(self.tree.get(operand)));
                self.text(keyword);
                self.doc.space();
                let inner = self.tree.get(operand);
                let chains = operand == otherwise
                    && inner.shape == Shape::Conditional
                    && !inner.is_parenthesized();
                if chains {
                    node = inner;
                } else {
                    self.expression(operand);
                    if operand == otherwise {
                        return;
                    }
                }
            }
        }
    }

    fn lambda(&mut self, node: Node) {
        self.token(node.first as usize);
        let mut id = node.child;
        while id != NONE {
            let parameter = self.tree.get(id);
            if parameter.next == NONE {
                let mut colon = self.start(parameter) - 1;
                while self.kind(colon) != Kind::Colon {
                    colon -= 1;
                }
                self.token(colon);
                self.doc.space();
                self.lambda_body(id);
                return;
            }
            self.doc.space();
            self.expression(id);
            let after = self.after(parameter);
            if self.kind(after) == Kind::Comma && self.kind(after + 1) != Kind::Colon {
                self.token(after);
            }
            id = parameter.next;
        }
    }

    fn tuple(&mut self, node: Node) {
        let (open, close) = (node.first as usize, node.last as usize);
        if node.child == NONE {
            return self.empty_brackets(open, close);
        }
        let single = self.tree.get(node.child);
        if single.next == NONE {
            return self.brackets(open, close, |layout| {
                layout.expression(node.child);
                layout.token(layout.after(single));
            });
        }
        self.brackets(open, close, |layout| layout.items(node.child));
    }

    /// Writes a tuple that has no parentheses of its own inside other brackets.
    fn bare_tuple(&mut self, node: Node) {
        let single = self.tree.get(node.child);
        if single.next == NONE {
            self.expression(node.child);
            return self.token(self.after(single));
        }
        self.doc.open(Group::Fits);
        self.items(node.child);
        self.doc.close();
    }

    pub(super) fn empty_brackets(&mut self, open: usize, close: usize) {
        self.token(open);
        if self.has_comment_before(close) {
            self.after_open_empty(open, close);
        } else {
            self.text(close);
        }
    }

    fn after_open_empty(&mut self, open: usize, close: usize) {
        self.open_brackets();
        self.end_of_line_comments(open + 1);
        self.doc.indent(Breaks::WithGroup);
        self.closing_comments(close);
        self.doc.dedent(Breaks::WithGroup);
        self.doc.hard_line();
        self.text(close);
        self.doc.close();
    }

    fn collection(&mut self, node: Node) {
        let (open, close) = (node.first as usize, node.last as usize);
        if node.child == NONE {
            return self.empty_brackets(open, close);
        }
        if self.hugs_only(node.child) {
            return self.hug(open, close, |layout| layout.expression(node.child));
        }
        self.brackets(open, close, |layout| layout.items(node.child));
    }

    fn generator(&mut self, node: Node) {
        if node.detail == Kind::End {
            return self.comprehension(node);
        }
        self.brackets(node.first as usize, node.last as usize, |layout| {
            layout.comprehension(node);
        });
    }

    pub(super) fn comprehension(&mut self, node: Node) {
        self.doc.open(Group::Fits);
        let mut id = node.child;
        while id != NONE {
            let piece = self.tree.get(id);
            self.expression(id);
            self.end_of_line_comments(self.after(piece));
            if piece.next != NONE {
                self.doc.line(true, Breaks::WithGroup);
            }
            id = piece.next;
        }
        self.doc.close();
    }

    fn clause(&mut self, node: Node) {
        let target = self.tree.get(node.child);
        if node.detail != Kind::For || target.shape != Shape::Bare {
            return self.pieces(node);
        }
        let end = self.after(target);
        self.token(node.first as usize);
        let mut id = target.child;
        while id != NONE {
            let item = self.tree.get(id);
            self.space_or_comment_line(self.start(item));
            self.expression(id);
            if item.next != NONE {
                self.token(self.after(item));
            }
            id = item.next;
        }
        self.space_or_comment_line(end);
        self.token(end);
        self.space_or_comment_line(self.start(self.tree.get(target.next)));
        self.expression(target.next);
    }

    fn item(&mut self, node: Node) {
        self.expression(node.child);
        let key = self.tree.get(node.child);
        self.token(self.after(key));
        self.space_or_comment_line(self.start(self.tree.get(key.next)));
        self.expression(key.next);
    }

    fn binary(&mut self, id: u32) {
        let low = self.stack.len();
        self.stack.extend(self.tree.children(id));
        let high = self.stack.len();
        let has_strings = (low..high).step_by(2).any(|at| self.is_split_string(at));
        let opened = self.open_operands();
        if has_strings {
            self.around_strings(low, high);
        } else {
            self.operators(low, high);
        }
        self.close_if(opened);
        self.stack.truncate(low);
    }

    fn is_split_string(&self, at: usize) -> bool {
        let node = self.tree.get(self.stack[at]);
        node.shape == Shape::String && node.first != node.last && !node.is_parenthesized()
    }

    /// Writes operands around adjacent string literals, which break before any operator does.
    fn around_strings(&mut self, low: usize, high: usize) {
        let mut from = low;
        for at in (low..=high).step_by(2) {
            let is_string = at < high && self.is_split_string(at);
            if !is_string && at + 1 < high {
                continue;
            }
            let to = if is_string { at } else { high };
            if to > from {
                self.around_string(from, to);
            }
            if is_string {
                let node = self.tree.get(self.stack[at]);
                self.string_parts(node);
            }
            from = at + 1;
        }
    }

    /// Writes what is between two strings: operands, and the operators next to the strings.
    fn around_string(&mut self, low: usize, high: usize) {
        let is_operator =
            |layout: &Self, at: usize| layout.tree.get(layout.stack[at]).shape == Shape::Operator;
        let opened = self.open_operands();
        let first = low + usize::from(is_operator(self, low));
        if first > low {
            self.operator(low);
        }
        let last = high - usize::from(high > first && is_operator(self, high - 1));
        if last > first {
            self.operators(first, last);
        }
        if last < high {
            self.operator(last);
        }
        self.close_if(opened);
    }

    fn operand_group(&mut self, low: usize, high: usize) {
        if high - low == 1 {
            return self.expression(self.stack[low]);
        }
        self.comments_before(self.start(self.tree.get(self.stack[low])));
        let opened = self.open_operands();
        self.operators(low, high);
        self.close_if(opened);
    }

    /// Writes operands and operators, breaking at the loosest operators first.
    fn operators(&mut self, low: usize, high: usize) {
        let precedence = |layout: &Self, at: usize| {
            Precedence::for_breaks(layout.tree.get(layout.stack[at]).detail)
        };
        let lowest = (low + 1..high)
            .step_by(2)
            .filter_map(|at| precedence(self, at))
            .min();
        let mut from = low;
        for at in (low + 1..high).step_by(2) {
            if precedence(self, at) == lowest {
                self.operand_group(from, at);
                self.operator(at);
                from = at + 1;
            }
        }
        self.operand_group(from, high);
    }

    fn operator(&mut self, at: usize) {
        let node = self.tree.get(self.stack[at]);
        let next = self.start(self.tree.get(self.stack[at + 1]));
        let own_line = self.has_own_line_comment_before(next)
            && !self.has_own_line_comment_before(node.first as usize);
        self.end_of_line_comments(node.first as usize);
        if !self.has_comment_before(node.first as usize) {
            self.end_of_line_comments(next);
        }
        let spaced = self.tokens[node.first as usize].space;
        self.line(spaced);
        self.operator_text(at);
        if own_line && !self.is_unbreakable() {
            self.end_of_line_comments(next);
            self.doc.hard_line();
        } else if spaced {
            self.doc.space();
        }
    }

    fn operator_text(&mut self, at: usize) {
        let node = self.tree.get(self.stack[at]);
        self.token(node.first as usize);
        if node.last > node.first {
            self.spaced_token(node.last as usize);
        }
    }
}
