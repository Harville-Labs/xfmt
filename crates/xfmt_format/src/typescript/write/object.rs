use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node, flag},
    },
    Writer,
    assignment::Side,
};

impl Writer<'_> {
    pub(super) fn object(&mut self, node: &Node) {
        let is_pattern = self.is_pattern_above(0);
        let is_parameter = is_pattern && self.is_whole_parameter();
        let is_broken = if is_pattern {
            !is_parameter && self.has_nested_pattern(node.a)
        } else {
            node.has(flag::OPENED)
        };
        let is_open = is_parameter && self.is_hugged_parameter();
        self.members(node, is_broken, is_open, |w, is_last| {
            if !is_last || !(is_pattern && w.is_last_a_rest(node.a)) {
                w.word_or_break(",", is_last);
            }
        });
    }

    /// Writes a separator that the last item only has when it ends a line.
    fn word_or_break(&mut self, text: &'static str, is_last: bool) {
        if is_last {
            self.doc.word_when(text, When::BROKEN);
        } else {
            self.word(text);
        }
    }

    fn is_last_a_rest(&self, first: u32) -> bool {
        let last = self.tree.list(first).last();
        last.is_some_and(|last| self.is(last, Kind::Spread))
    }

    /// Writes `{ ... }` with one member to a line once it breaks.
    pub(super) fn members(
        &mut self,
        node: &Node,
        is_broken: bool,
        is_open: bool,
        mut separate: impl FnMut(&mut Self, bool),
    ) {
        if node.a == NONE {
            return self.empty("{", "}", node.end);
        }
        if !is_open {
            self.doc.open(if is_broken {
                Group::Broken
            } else {
                Group::Fits
            });
        }
        self.word("{");
        self.doc.indent(When::BROKEN);
        self.doc.line(true, When::BROKEN);
        self.list(node.a, |w, item, member| {
            w.node(item);
            if member.next == NONE {
                w.trailing_last(member.end, node.end - 1);
                separate(w, true);
                w.closing(node.end - 1);
                return;
            }
            let next = w.get(member.next).start;
            w.trailing(member.end, next);
            separate(w, false);
            let position = w.next_position(next);
            if w.is_blank_before(position) {
                w.doc.hard_line(true);
            } else {
                w.doc.line(true, When::BROKEN);
            }
        });
        self.doc.dedent(When::BROKEN);
        self.doc.line(true, When::BROKEN);
        self.word("}");
        if !is_open {
            self.doc.close();
        }
    }

    /// Whether the object or array `distance` above the end of the path is a pattern.
    pub(super) fn is_pattern_above(&self, distance: usize) -> bool {
        let mut nodes = self.path.iter().rev().skip(distance).copied().peekable();
        let Some(mut inner) = nodes.next() else {
            return false;
        };
        while let Some(outer) = nodes.next() {
            let node = self.tree.get(outer);
            let goes_on = match node.kind {
                Kind::Property => node.b == inner,
                Kind::Object | Kind::Array | Kind::Spread => true,
                Kind::Assignment => {
                    let is_default = matches!(
                        nodes.peek().and_then(|&above| self.kind(above)),
                        Some(Kind::Property | Kind::Array)
                    );
                    if !is_default || node.a != inner {
                        return node.a == inner;
                    }
                    true
                }
                Kind::Declarator | Kind::Parameter | Kind::Catch | Kind::ForIn | Kind::ForOf => {
                    return node.a == inner;
                }
                _ => false,
            };
            if !goes_on {
                return false;
            }
            inner = outer;
        }
        false
    }

    fn is_whole_parameter(&self) -> bool {
        matches!(self.parent_kind(), Some(Kind::Parameter | Kind::Catch))
    }

    /// Whether this object is the one parameter that shares its brackets with the list.
    fn is_hugged_parameter(&self) -> bool {
        self.parent_kind() == Some(Kind::Parameter)
            && self
                .ancestor(1)
                .is_some_and(|(_, function)| self.hugs_parameter(self.parameters_of(&function)))
    }

    fn has_nested_pattern(&self, first: u32) -> bool {
        self.tree.list(first).any(|member| {
            let property = self.tree.get(member);
            let value = match self.kind(property.b) {
                Some(Kind::Assignment) => self.tree.get(property.b).a,
                _ => property.b,
            };
            property.kind == Kind::Property
                && self.is(value, Kind::Object)
                && self.tree.get(value).a != NONE
        })
    }

    pub(super) fn property(&mut self, node: &Node) {
        let side = Side {
            left: node.a,
            operator: ":",
            right: node.b,
        };
        self.assigned(node, side, |w| w.key(node.a, node.has(flag::COMPUTED)));
    }

    pub(super) fn shorthand(&mut self, node: &Node) {
        self.node(node.a);
        if node.b != NONE {
            self.word(" = ");
            self.node(node.b);
        }
    }
}
