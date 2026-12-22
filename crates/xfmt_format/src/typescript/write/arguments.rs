use super::{
    super::{
        layout::{Group, Id, When},
        node::{Kind, NONE, Node, flag},
    },
    Place, Writer,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hug {
    None,
    First,
    Last,
}

impl Writer<'_> {
    /// Writes the arguments of a call or `new`.
    pub(super) fn arguments(&mut self, call: &Node) {
        let node = self.get(call.c);
        if node.a == NONE {
            if node.end == node.start {
                return self.word("()");
            }
            return self.empty("(", ")", node.end);
        }
        let has_comments = self.has_comment_between(&node);
        if !has_comments && self.is_effect_call(node.a) {
            return self.effect(node.a);
        }
        if self.has_lone_template(call) {
            return self.flat_arguments(call);
        }
        let is_import = self.is_import(call.a);
        if self.composes_functions(node.a) || self.has_blank_line(node.a) {
            return self.plain_arguments(&node, Group::Broken, is_import);
        }
        if self.style.hug && !has_comments && self.holds_only_brackets(node.a) {
            self.word("(");
            self.node(node.a);
            return self.word(")");
        }
        match self.hugged_side(node.a) {
            Hug::None => self.plain_arguments(&node, Group::Fits, is_import),
            side => self.hugging_arguments(&node, side),
        }
    }

    /// Whether a comment is next to an argument, not inside one.
    fn has_comment_between(&self, node: &Node) -> bool {
        if !self.has_comment_in(node.start, node.end) {
            return false;
        }
        let mut from = node.start;
        for id in self.tree.list(node.a) {
            let child = self.tree.get(id);
            if self.has_comment_in(from, child.start) {
                return true;
            }
            from = child.end;
        }
        self.has_comment_in(from, node.end)
    }

    /// Whether the sole argument brings brackets of its own that can share both lines.
    fn holds_only_brackets(&self, first: u32) -> bool {
        let node = self.tree.get(first);
        node.next == NONE
            && match node.kind {
                Kind::Object | Kind::Array => node.a != NONE,
                _ => false,
            }
    }

    fn plain_arguments(&mut self, node: &Node, group: Group, is_import: bool) {
        self.group(group, |w| {
            w.word("(");
            w.bracketed(When::BROKEN, |w| {
                w.list(node.a, |w, item, child| {
                    w.node(item);
                    w.after_argument(node, &child, !is_import);
                });
                w.closing(node.end - 1);
            });
            w.word(")");
        });
    }

    fn after_argument(&mut self, node: &Node, child: &Node, allows_comma: bool) {
        if child.next == NONE {
            self.trailing_last(child.end, node.end - 1);
            if allows_comma {
                self.doc.word_when(",", When::BROKEN);
            }
            return;
        }
        let next = self.get(child.next).start;
        self.trailing(child.end, next);
        self.word(",");
        self.doc.line(true, When::BROKEN);
        if self.is_blank_before(self.next_position(next)) {
            self.doc.line(false, When::BROKEN);
        }
    }

    fn hugging_arguments(&mut self, node: &Node, side: Hug) {
        let id = self.doc.open(Group::Hugging);
        self.word("(");
        self.bracketed(When::BROKEN, |w| {
            w.list(node.a, |w, item, child| {
                let is_target = if side == Hug::First {
                    item == node.a
                } else {
                    child.next == NONE
                };
                if is_target {
                    w.target(id, item);
                } else {
                    w.node(item);
                }
                w.after_argument(node, &child, true);
            });
            w.closing(node.end - 1);
        });
        self.word(")");
        self.doc.close();
    }

    fn target(&mut self, id: Id, item: u32) {
        self.doc.open(Group::Target);
        self.place = Place::Hugged(id);
        self.node(item);
        self.place = Place::Elsewhere;
        self.doc.close();
    }

    fn hugged_side(&self, first: u32) -> Hug {
        if self.can_hug_first(first) {
            return Hug::First;
        }
        let (mut last, mut before, mut count) = (first, NONE, 1);
        while self.tree.get(last).next != NONE {
            before = last;
            last = self.tree.get(last).next;
            count += 1;
        }
        let node = self.tree.get(last);
        let from = if before == NONE {
            node.start
        } else {
            self.tree.get(before).end
        };
        if !self.can_hug(last) || self.has_comment_in(from, node.start) {
            return Hug::None;
        }
        if before != NONE {
            let kind = self.kind(before);
            let is_effect = count == 2 && kind == Some(Kind::ArrowFunction);
            if kind == Some(node.kind)
                || is_effect && node.kind == Kind::Array
                || node.kind == Kind::Array && self.is_numeric(node)
            {
                return Hug::None;
            }
        }
        Hug::Last
    }

    fn can_hug_first(&self, first: u32) -> bool {
        let node = self.tree.get(first);
        let second = node.next;
        if second == NONE || self.tree.get(second).next != NONE {
            return false;
        }
        let is_function = self.is_function(first) && self.has_block_body(node);
        is_function
            && !self.is_function(second)
            && !self.is(second, Kind::Conditional)
            && self.is_probably_short_argument(second)
            && !self.can_hug(second)
            && !self.has_comment_in(node.end, self.tree.get(second).start)
    }

    fn can_hug(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        match node.kind {
            Kind::Object | Kind::Array => {
                node.a != NONE || self.has_comment_in(node.start, node.end)
            }
            Kind::TypeAssertion => self.can_hug(node.b),
            Kind::Cast => self.can_hug(node.a),
            Kind::Function => true,
            Kind::ArrowFunction => self.can_hug_arrow(node, false),
            _ => false,
        }
    }

    fn can_hug_arrow(&self, node: &Node, is_inner: bool) -> bool {
        let returns = self.tree.get(node.a).c;
        let body = self.tree.get(node.b);
        let is_block = body.kind == Kind::Block;
        if returns != NONE && self.is(returns, Kind::TypeName) && !(is_block && body.a != NONE) {
            return false;
        }
        match body.kind {
            Kind::Block | Kind::Object | Kind::Array | Kind::Element => true,
            Kind::ArrowFunction => self.can_hug_arrow(body, true),
            Kind::Call | Kind::Conditional => !is_inner,
            _ => false,
        }
    }

    /// Whether there are several functions among the arguments, as in `pipe(a => b, c => d)`.
    fn composes_functions(&self, first: u32) -> bool {
        if self.tree.get(first).next == NONE {
            return false;
        }
        let mut functions = 0;
        for id in self.tree.list(first) {
            let node = self.tree.get(id);
            match node.kind {
                Kind::Function | Kind::ArrowFunction => functions += 1,
                Kind::Call => {
                    let arguments = self.tree.get(node.c).a;
                    if self
                        .tree
                        .list(arguments)
                        .any(|argument| self.is_function(argument))
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
        functions > 1
    }

    fn has_blank_line(&self, first: u32) -> bool {
        self.tree.list(first).skip(1).any(|id| {
            let start = self.tree.get(id).start;
            self.is_blank_before(start)
        })
    }

    /// Whether the arguments are like those of React's `useEffect`.
    fn is_effect_call(&self, first: u32) -> bool {
        let node = self.tree.get(first);
        let second = node.next;
        if node.kind != Kind::ArrowFunction || second == NONE {
            return false;
        }
        let list = self.tree.get(second);
        let has_parameters = self.tree.get(self.tree.get(node.a).b).a != NONE;
        !has_parameters
            && self.is(node.b, Kind::Block)
            && list.next == NONE
            && list.kind == Kind::Array
            && self.tree.list(list.a).all(|item| {
                matches!(
                    self.kind(item),
                    Some(Kind::Name | Kind::Member | Kind::String | Kind::Number)
                ) && !self.tree.get(item).has(flag::PARENTHESIZED)
            })
    }

    fn effect(&mut self, first: u32) {
        self.word("(");
        self.node(first);
        self.word(", ");
        self.node(self.get(first).next);
        self.word(")");
    }
}
