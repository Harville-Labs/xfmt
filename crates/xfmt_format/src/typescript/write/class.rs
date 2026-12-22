use super::{
    super::{
        layout::{BROKEN, FLAT, Group, Id, When},
        node::{Kind, NONE, Node, flag},
    },
    Writer,
    assignment::Side,
};

impl Writer<'_> {
    pub(super) fn class(&mut self, node: &Node) {
        if self.parent_kind() != Some(Kind::Export) || !self.is_decorated_before(node) {
            self.decorators(node.e, true);
        }
        if node.has(flag::DECLARE) {
            self.word("declare ");
        }
        if node.has(flag::ABSTRACT) {
            self.word("abstract ");
        }
        self.word("class");
        if node.c == NONE {
            if node.a != NONE {
                self.word(" ");
                self.node(node.a);
            }
            self.node(node.b);
            self.word(" ");
            return self.class_body(node.d);
        }
        let heritage = self.get(node.c);
        let implements = heritage.c != NONE;
        let is_grouped = implements || {
            let last = [node.b, node.a].into_iter().find(|&id| id != NONE);
            let from = last.map_or(node.start, |id| self.get(id).end);
            self.has_comment_in(from, self.get(node.d).start)
        };
        if !is_grouped {
            self.class_name(node);
            self.word(" ");
            self.path.push(node.c);
            self.superclass(&heritage);
            self.path.pop();
            self.word(" ");
            return self.class_body(node.d);
        }
        let group = self.doc.open(Group::Fits);
        let indents_name = implements && heritage.a != NONE;
        if indents_name {
            self.doc.indent(When::ALWAYS);
        }
        let types = self.class_name(node);
        if !indents_name {
            self.doc.indent(When::ALWAYS);
        }
        self.path.push(node.c);
        let line = |w: &mut Self| {
            if node.b == NONE || indents_name {
                w.doc.line(true, When::ALWAYS);
            } else {
                w.doc.line(true, When::group(types, FLAT));
            }
        };
        if heritage.a != NONE {
            line(self);
            self.superclass(&heritage);
        }
        if implements {
            line(self);
            self.word("implements");
            self.group(Group::Fits, |w| {
                w.indented(|w| {
                    w.doc.line(true, When::ALWAYS);
                    w.type_list(heritage.c);
                });
            });
        }
        self.doc.dedent(When::ALWAYS);
        self.path.pop();
        self.doc.close();
        if self.get(node.d).a == NONE {
            self.word(" ");
        } else {
            self.doc.line(true, When::group(group, BROKEN));
        }
        self.class_body(node.d);
    }

    /// Writes a class's name and type parameters. Returns the group of the latter.
    fn class_name(&mut self, node: &Node) -> Id {
        if node.a != NONE {
            self.word(" ");
            self.node(node.a);
        }
        let types = self.doc.next_id();
        self.node(node.b);
        types
    }

    fn superclass(&mut self, heritage: &Node) {
        self.word("extends ");
        self.node(heritage.a);
        self.node(heritage.b);
    }

    /// Writes types separated by commas.
    pub(super) fn type_list(&mut self, first: u32) {
        self.list(first, |w, item, child| {
            w.node(item);
            if child.next != NONE {
                w.trailing(child.end, w.get(child.next).start);
                w.word(",");
                w.doc.line(true, When::ALWAYS);
            }
        });
    }

    /// Whether the decorators of an exported class come before `export`.
    pub(super) fn is_decorated_before(&self, class: &Node) -> bool {
        class.e == NONE
    }

    /// Writes decorators, each on its own line when `is_split`.
    pub(super) fn decorators(&mut self, first: u32, is_split: bool) {
        if first == NONE {
            return;
        }
        let is_split = is_split || self.has_split_decorators(first);
        self.list(first, |w, item, child| {
            w.node(item);
            let next = if child.next == NONE {
                child.end
            } else {
                w.get(child.next).start
            };
            w.trailing(child.end, next);
            if is_split {
                w.doc.hard_line(false);
            } else {
                w.word(" ");
            }
        });
    }

    fn has_split_decorators(&self, first: u32) -> bool {
        self.tree.list(first).any(|item| {
            let end = self.tree.get(item).end as usize;
            self.source[end..]
                .iter()
                .take_while(|byte| byte.is_ascii_whitespace())
                .any(|&byte| byte == b'\n')
        })
    }

    pub(super) fn member_decorators(&mut self, node: &Node) {
        self.decorators(node.e, false);
    }

    fn class_body(&mut self, id: u32) {
        let node = self.get(id);
        if node.a == NONE {
            return self.empty("{", "}", node.end);
        }
        self.path.push(id);
        self.word("{");
        self.indented(|w| {
            w.doc.hard_line(false);
            w.list(node.a, |w, item, child| {
                w.line_node(item);
                if child.next == NONE {
                    w.leftovers(child.end);
                    w.trailing_last(child.end, node.end - 1);
                    w.closing(node.end - 1);
                    return;
                }
                let next = w.get(child.next).start;
                w.leftovers(child.end);
                w.trailing(child.end, next);
                let position = w.next_position(next);
                w.doc.hard_line(w.is_blank_before(position));
            });
        });
        self.doc.hard_line(false);
        self.word("}");
        self.path.pop();
    }

    pub(super) fn field(&mut self, node: &Node) {
        self.member_decorators(node);
        self.modifiers(node);
        let side = Side {
            left: node.a,
            operator: "=",
            right: node.c,
        };
        self.assigned(node, side, |w| {
            w.key(node.a, node.has(flag::COMPUTED));
            w.optional_mark(node);
            w.annotation(node.b);
        });
        self.semicolon(node);
    }
}
