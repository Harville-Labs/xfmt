use xfmt_layout::{Breaks, Group};

use super::{
    layout::{Layout, Level},
    node::{NONE, Node, Shape},
    token::Kind,
};

const CALLS_BEFORE_ONE_PER_LINE: usize = 2;

pub(super) fn is_link(shape: Shape) -> bool {
    matches!(shape, Shape::Call | Shape::Subscript | Shape::Attribute)
}

impl Layout<'_> {
    /// Whether a method chain has enough calls to read best with one call per line.
    pub(super) fn is_long_chain(&self, id: u32) -> bool {
        let mut calls = 0;
        let mut node = self.tree.get(id);
        while is_link(node.shape) {
            let value = self.tree.get(node.child);
            if node.shape == Shape::Attribute
                && (value.is_parenthesized()
                    || matches!(value.shape, Shape::Call | Shape::Subscript))
            {
                calls += 1;
            }
            if node.shape == Shape::Attribute
                && self.has_own_line_comment_between(value.last as usize, node.last as usize - 1)
            {
                return true;
            }
            if value.is_parenthesized() {
                break;
            }
            node = value;
        }
        calls >= CALLS_BEFORE_ONE_PER_LINE
    }

    /// Writes attribute access, calls and subscripts from the innermost value outwards.
    pub(super) fn chain(&mut self, id: u32) {
        let low = self.stack.len();
        let mut base = id;
        while is_link(self.tree.get(base).shape)
            && (base == id || !self.tree.get(base).is_parenthesized())
        {
            self.stack.push(base);
            base = self.tree.get(base).child;
        }
        let splits = self.level == Level::Brackets && self.is_long_chain(id);
        if splits {
            self.doc.open(Group::Fits);
        }
        let high = self.stack.len();
        let node = self.tree.get(base);
        self.chain_base(base, node, self.tree.get(self.stack[high - 1]).shape);
        let mut after_call = node.is_parenthesized();
        for at in (low..high).rev() {
            let link = self.tree.get(self.stack[at]);
            match link.shape {
                Shape::Attribute => {
                    let dot = link.last as usize - 1;
                    if splits && (after_call || self.has_own_line_comment_before(dot)) {
                        self.end_of_line_comments(dot);
                        self.doc.line(false, Breaks::WithGroup);
                    }
                    self.token(dot);
                    self.token(dot + 1);
                    after_call = false;
                }
                Shape::Call => {
                    let first = self.tree.get(link.child).next;
                    self.arguments(first, link.last as usize);
                    after_call = true;
                }
                _ => {
                    self.subscript(link);
                    after_call = true;
                }
            }
        }
        self.stack.truncate(low);
        self.close_if(splits);
    }

    fn chain_base(&mut self, id: u32, node: Node, first_link: Shape) {
        let text = &self.tokens[node.first as usize].source(self.source);
        let is_integer = node.shape == Shape::Number
            && first_link == Shape::Attribute
            && !node.is_parenthesized()
            && text
                .iter()
                .all(|byte| byte.is_ascii_digit() || *byte == b'_');
        if is_integer {
            self.doc.byte(b'(');
            self.bare(id);
            self.doc.byte(b')');
        } else {
            self.expression(id);
        }
    }

    fn subscript(&mut self, link: Node) {
        let index = self.tree.get(link.child).next;
        let close = link.last as usize;
        let open = self.tokens[close].pair as usize;
        self.brackets(open, close, |layout| {
            if index != NONE {
                layout.expression(index);
            }
        });
    }

    /// Writes call arguments, given the first one and the closing parenthesis.
    pub(super) fn arguments(&mut self, first: u32, close: usize) {
        let open = self.tokens[close].pair as usize;
        if first == NONE {
            return self.empty_brackets(open, close);
        }
        let only = self.tree.get(first);
        let is_sole = only.next == NONE && self.after(only) == close;
        if is_sole && self.is_multiline_string(only) && !only.is_parenthesized() {
            let last = only.last as usize;
            let gap = self.tokens[open].end as usize..self.tokens[last].start as usize;
            if !self.has_comment_between(open, close) && !self.source[gap].contains(&b'\n') {
                self.token(open);
                self.open_brackets();
                self.token(last);
                self.doc.close();
                return self.text(close);
            }
        }
        if is_sole && self.hugs_only(first) {
            return self.hug(open, close, |layout| layout.expression(first));
        }
        self.brackets(open, close, |layout| {
            if only.shape == Shape::Generator && only.detail == Kind::End {
                return layout.expression(first);
            }
            layout.doc.open(Group::Fits);
            layout.items(first);
            layout.doc.close();
        });
    }

    /// Whether an item is alone in its brackets and has brackets of its own, so that the two
    /// pairs can share lines and one level of indentation.
    pub(super) fn hugs_only(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        let after = self.after(node);
        self.style.hug
            && node.next == NONE
            && self.kind(after).closes()
            && !node.is_parenthesized()
            && self.has_own_brackets(node)
            && !self.has_comment_between(self.start(node) - 1, self.start(node))
            && !self.has_comment_between(after - 1, after)
    }

    fn has_own_brackets(&self, node: Node) -> bool {
        match node.shape {
            Shape::List | Shape::Set | Shape::Dict | Shape::Tuple => node.child != NONE,
            Shape::Generator => node.detail != Kind::End,
            Shape::Star | Shape::DoubleStar | Shape::Keyword => {
                let value = self.tree.get(node.child);
                !value.is_parenthesized()
                    && !matches!(
                        value.shape,
                        Shape::Star | Shape::DoubleStar | Shape::Keyword
                    )
                    && self.has_own_brackets(value)
            }
            Shape::Call => {
                let mut callee = self.tree.get(node.child);
                if callee.next == NONE {
                    return false;
                }
                while callee.shape == Shape::Attribute && !callee.is_parenthesized() {
                    callee = self.tree.get(callee.child);
                }
                callee.shape == Shape::Name && !callee.is_parenthesized()
            }
            _ => false,
        }
    }

    pub(super) fn hug(&mut self, open: usize, close: usize, body: impl FnOnce(&mut Self)) {
        self.token(open);
        self.open_brackets();
        let hug = self.doc.open(Group::Hug);
        let outer = std::mem::replace(&mut self.level, Level::Optional(hug));
        let breaks = Breaks::OnlyInside(hug);
        self.doc.indent(breaks);
        self.doc.line(false, breaks);
        body(self);
        self.doc.dedent(breaks);
        self.doc.line(false, breaks);
        self.level = outer;
        self.text(close);
        self.doc.close();
        self.doc.close();
    }
}
