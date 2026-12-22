use super::{
    super::{
        layout::{BROKEN, Group, HUG, When},
        node::{Kind, NONE, Node, flag},
    },
    Place, Writer,
};

impl Writer<'_> {
    pub(super) fn arrow(&mut self, id: u32, node: &Node, place: Place) {
        let body = self.get(node.b);
        if body.kind == Kind::ArrowFunction {
            return self.arrow_chain(id, node, place);
        }
        self.group(Group::Fits, |w| {
            w.arrow_head(node, place);
            w.word(" =>");
            w.arrow_body(node, place, false);
        });
    }

    fn arrow_head(&mut self, node: &Node, place: Place) {
        if node.has(flag::ASYNC) {
            self.word("async ");
        }
        self.signature_of(node.a, place);
    }

    /// Whether a body stays on the line of the arrow, because it opens a bracket there.
    fn stays_on_line(&self, arrow: &Node) -> bool {
        let body = self.tree.get(arrow.b);
        match body.kind {
            Kind::Block | Kind::Object | Kind::Array | Kind::Element => true,
            Kind::Template | Kind::Tagged => {
                self.has_newline(body.start, body.end)
                    && !self.has_newline(self.tree.get(arrow.a).end, body.start)
            }
            _ => false,
        }
    }

    fn arrow_body(&mut self, node: &Node, place: Place, is_chained: bool) {
        let body = self.get(node.b);
        let signature_end = self.get(node.a).end;
        self.trailing_before_arrow(signature_end, body.start);
        self.wrapped_head = NONE;
        if body.kind == Kind::Object {
            self.wrapped_head = node.b;
        } else if body.kind != Kind::Block {
            let head = self.leftmost(node.b);
            if self.is(head, Kind::Object) {
                self.wrapped_head = head;
            }
        }
        let breaks_for_comment = body.kind != Kind::Element && self.breaks_line_before(body.start);
        if self.stays_on_line(node) && !breaks_for_comment {
            self.word(" ");
            return self.node(node.b);
        }
        if body.kind == Kind::Sequence {
            self.word(" (");
            self.group(Group::Fits, |w| {
                w.bracketed(When::ALWAYS, |w| {
                    w.group(Group::Fits, |w| w.unwrapped(node.b));
                });
            });
            return self.word(")");
        }
        let is_conditional = body.kind == Kind::Conditional && self.wrapped_head == NONE;
        let has_soft_line = !is_chained
            && (matches!(place, Place::Hugged(_))
                || self.parent_kind() == Some(Kind::JsxExpression));
        let contents = |w: &mut Self| {
            w.indented(|w| {
                w.doc.line(true, When::ALWAYS);
                if w.has_comment_before(body.start) {
                    w.leading_on_own_line(body.start);
                }
                if is_conditional {
                    w.doc.word_when("(", When::FLAT);
                }
                w.node(node.b);
                if is_conditional {
                    w.doc.word_when(")", When::FLAT);
                }
            });
            if has_soft_line {
                if let Place::Hugged(arguments) = place {
                    w.doc.only(When::group(arguments, HUG));
                    w.doc.word_when(",", When::BROKEN);
                    w.doc.line(false, When::ALWAYS);
                    w.doc.end_only();
                } else {
                    w.doc.line(false, When::ALWAYS);
                }
            }
        };
        if is_chained {
            contents(self);
        } else {
            self.group(Group::Fits, contents);
        }
    }

    fn trailing_before_arrow(&mut self, signature_end: u32, body_start: u32) {
        if self.has_comment_before(body_start) {
            let rest = self.slice(signature_end, body_start);
            let arrow = memchr::memmem::find(rest, b"=>").unwrap_or(0) as u32;
            self.trailing_last(signature_end, signature_end + arrow);
        }
    }

    fn breaks_line_before(&self, position: u32) -> bool {
        self.has_comment_before(position)
            && self
                .comments_until(position)
                .any(|comment| !comment.is_block || self.has_newline(comment.start, position))
    }

    /// Writes a sequence without parentheses.
    pub(super) fn unwrapped(&mut self, id: u32) {
        let node = self.get(id);
        self.path.push(id);
        self.list(node.a, |w, item, child| {
            w.node(item);
            if child.next != NONE {
                w.word(",");
                w.doc.line(true, When::ALWAYS);
            }
        });
        self.path.pop();
    }

    /// Whether an arrow in a chain has more than names and their types before it.
    fn has_rich_signature(&self, node: &Node) -> bool {
        let signature = self.tree.get(node.a);
        let first = self.tree.get(signature.b).a;
        signature.a != NONE
            || first != NONE
                && (signature.c != NONE
                    || self.tree.list(first).any(|parameter| {
                        let parameter = self.tree.get(parameter);
                        !self.is(parameter.a, Kind::Name)
                            || parameter.c != NONE
                            || parameter.has(flag::REST)
                    }))
    }

    /// Writes `a => b => c => body` with all the heads together, in a loop.
    fn arrow_chain(&mut self, id: u32, node: &Node, place: Place) {
        let depth = self.path.len();
        let is_callee = self
            .ancestor(0)
            .is_some_and(|(_, parent)| parent.kind == Kind::Call && parent.a == id);
        let is_assigned = matches!(place, Place::Assigned { .. });
        let breaks_first = is_assigned || is_callee;
        let heads_place = if matches!(place, Place::Hugged(_)) {
            place
        } else {
            Place::Elsewhere
        };
        self.doc.open(Group::Fits);
        let heads = self.doc.open(match place {
            Place::Hugged(id) => Group::FlatInHug(id),
            _ => Group::Fits,
        });
        if breaks_first {
            self.doc.indent(When::ALWAYS);
            self.doc.line(is_assigned, When::ALWAYS);
        }
        self.doc.open(Group::Fits);
        let mut last = *node;
        let mut is_broken = self.has_rich_signature(node);
        self.arrow_head(node, heads_place);
        if !breaks_first {
            self.doc.indent(When::ALWAYS);
        }
        while self.is(last.b, Kind::ArrowFunction) {
            let next = self.get(last.b);
            self.trailing_before_arrow(self.get(last.a).end, next.start);
            self.path.push(last.b);
            self.word(" =>");
            self.doc.line(true, When::ALWAYS);
            if self.has_comment_before(next.start) {
                self.leading_on_own_line(next.start);
            }
            self.arrow_head(&next, heads_place);
            is_broken |= self.has_rich_signature(&next);
            last = next;
        }
        if is_broken {
            self.doc.break_parent();
        }
        self.doc.close();
        self.doc.dedent(When::ALWAYS);
        self.doc.close();
        self.word(" =>");
        let when = When::group(heads, BROKEN);
        self.doc.indent(when);
        self.arrow_body(&last, place, true);
        self.doc.dedent(when);
        self.path.truncate(depth);
        if is_callee {
            self.doc.line(false, when);
        }
        self.doc.close();
    }
}
