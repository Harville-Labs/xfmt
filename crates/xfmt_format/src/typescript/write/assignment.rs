use super::{
    super::{
        layout::{BROKEN, Group, When},
        node::{Kind, NONE, Node, flag},
    },
    Place, Writer,
};

const LONGEST_SHORT_KEY: usize = 4;

/// Both sides of anything that gives a value to a name.
#[derive(Debug, Clone, Copy)]
pub(super) struct Side {
    pub(super) left: u32,
    pub(super) operator: &'static str,
    pub(super) right: u32,
}

/// Where a line may break between the two sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// After the operator, before a value that has no good place to break.
    AfterOperator,
    Never,
    /// After the operator, only when the start of the value does not fit.
    Fluid,
    /// Inside the left side first.
    LeftSide,
    Chain,
    ChainTail,
    ChainTailArrows,
}

impl Writer<'_> {
    pub(super) fn assignment(&mut self, _id: u32, node: &Node) {
        let side = Side {
            left: node.a,
            operator: node.op.text(),
            right: node.b,
        };
        self.assigned(node, side, |w| w.node(node.a));
    }

    pub(super) fn declarator(&mut self, node: &Node) {
        let side = Side {
            left: node.a,
            operator: "=",
            right: node.c,
        };
        self.assigned(node, side, |w| {
            w.node(node.a);
            if node.has(flag::DEFINITE) {
                w.word("!");
            }
            w.annotation(node.b);
        });
    }

    pub(super) fn annotation(&mut self, id: u32) {
        if id != NONE {
            self.word(": ");
            self.node(id);
        }
    }

    pub(super) fn assigned(&mut self, node: &Node, side: Side, write_left: impl FnOnce(&mut Self)) {
        if side.right == NONE {
            return write_left(self);
        }
        self.group(Group::Fits, |w| {
            let left = w.doc.open(Group::Fits);
            write_left(w);
            w.doc.close();
            let can_break_left = w.doc.can_break(left);
            let left_width = w.doc.flat_width(left);
            let right = w.get(side.right);
            let breaks_for_comment = w.breaks_for_comment(right.start);
            if w.has_comment_before(right.start) {
                let left_end = w.left_end(node, side);
                w.trailing(left_end, right.start);
            }
            if side.operator != ":" {
                w.word(" ");
            }
            w.word(side.operator);
            let layout = if breaks_for_comment {
                Layout::AfterOperator
            } else {
                w.assignment_layout(node, side, can_break_left, left_width)
            };
            w.right_of_assignment(side.right, layout);
        });
    }

    fn left_end(&self, node: &Node, side: Side) -> u32 {
        let annotation = match node.kind {
            Kind::Declarator | Kind::Field => node.b,
            Kind::TypeAlias => node.b,
            _ => NONE,
        };
        let last = if annotation == NONE {
            side.left
        } else {
            annotation
        };
        self.tree.get(last).end
    }

    /// Whether a comment before the right side ends its line.
    fn breaks_for_comment(&self, right_start: u32) -> bool {
        if !self.has_comment_before(right_start) {
            return false;
        }
        let mut comments = self.comments_until(right_start);
        comments.any(|comment| {
            !comment.is_block || self.has_newline(comment.end, right_start.min(comment.end + 200))
        })
    }

    fn right_of_assignment(&mut self, right: u32, layout: Layout) {
        self.was_commented = layout == Layout::AfterOperator;
        self.place = Place::Assigned {
            breaks_chain: layout == Layout::ChainTailArrows,
        };
        match layout {
            Layout::AfterOperator => {
                self.group(Group::Fits, |w| {
                    w.indented(|w| {
                        w.doc.line(true, When::ALWAYS);
                        w.node(right);
                    });
                });
            }
            Layout::Never => {
                self.word(" ");
                self.node(right);
            }
            Layout::Fluid => {
                let id = self.group(Group::Fits, |w| {
                    w.indented(|w| w.doc.line(true, When::ALWAYS));
                });
                self.doc.boundary();
                let when = When::group(id, BROKEN);
                self.doc.indent(when);
                self.group(Group::Fits, |w| w.node(right));
                self.doc.dedent(when);
            }
            Layout::LeftSide => {
                self.word(" ");
                self.group(Group::Fits, |w| w.node(right));
            }
            Layout::Chain => {
                self.doc.line(true, When::ALWAYS);
                self.node(right);
            }
            Layout::ChainTail => {
                self.indented(|w| {
                    w.doc.line(true, When::ALWAYS);
                    w.node(right);
                });
            }
            Layout::ChainTailArrows => {
                self.group(Group::Fits, |w| w.node(right));
            }
        }
        self.place = Place::Elsewhere;
    }

    fn assignment_layout(
        &self,
        node: &Node,
        side: Side,
        can_break_left: bool,
        left_width: usize,
    ) -> Layout {
        let right = self.tree.get(side.right);
        if let Some(layout) = self.chained_layout(node, right) {
            return layout;
        }
        let is_arrow_chain =
            right.kind == Kind::ArrowFunction && self.is(right.b, Kind::ArrowFunction);
        if is_arrow_chain {
            return Layout::ChainTailArrows;
        }
        let has_short_key = node.kind == Kind::Property
            && !node.has(flag::COMPUTED)
            && left_width <= LONGEST_SHORT_KEY;
        if self.breaks_after_operator(right, side.right, has_short_key) {
            return Layout::AfterOperator;
        }
        if self.never_breaks_after_operator(right, side.right, has_short_key) {
            let is_text = matches!(right.kind, Kind::Template | Kind::Tagged);
            let is_indexed = is_text && node.kind == Kind::Assignment && self.has_index(node.a);
            if is_indexed && !self.has_newline(right.start, right.end) {
                return Layout::AfterOperator;
            }
            return Layout::Never;
        }
        if self.has_complex_left(node) {
            return Layout::LeftSide;
        }
        if right.kind == Kind::ConditionalType {
            let has_arguments = [right.a, right.b].into_iter().any(|part| {
                let part = self.tree.get(part);
                part.kind == Kind::TypeName && part.b != NONE
            });
            return if has_arguments {
                Layout::AfterOperator
            } else {
                Layout::Fluid
            };
        }
        let is_text = right.kind == Kind::String || self.is_member_chain(side.right);
        if is_text || self.is_poorly_breakable(side.right) {
            return Layout::AfterOperator;
        }
        let is_fluid = matches!(
            node.kind,
            Kind::Declarator | Kind::Assignment | Kind::TypeAlias
        ) || !can_break_left;
        if node.kind == Kind::Property && can_break_left {
            Layout::LeftSide
        } else if is_fluid {
            Layout::Fluid
        } else {
            Layout::AfterOperator
        }
    }

    fn chained_layout(&self, node: &Node, right: &Node) -> Option<Layout> {
        if node.kind != Kind::Assignment && node.kind != Kind::Declarator {
            return None;
        }
        let is_tail = right.kind != Kind::Assignment;
        let (_, parent) = self.ancestor(0)?;
        let is_inside = node.kind == Kind::Assignment
            && matches!(parent.kind, Kind::Assignment | Kind::Declarator);
        let is_long = is_inside
            || !is_tail && {
                let next = self.tree.get(right.b);
                next.kind == Kind::Assignment
            };
        let is_long = is_long
            && (!is_tail
                || self.ancestor(1).is_some_and(|(_, outer)| {
                    !matches!(outer.kind, Kind::ExpressionStatement | Kind::Variables)
                }));
        if !is_long {
            return None;
        }
        Some(match () {
            () if !is_tail => Layout::Chain,
            () if right.kind == Kind::ArrowFunction && self.is(right.b, Kind::ArrowFunction) => {
                Layout::ChainTailArrows
            }
            () => Layout::ChainTail,
        })
    }

    fn breaks_after_operator(&self, right: &Node, id: u32, has_short_key: bool) -> bool {
        match right.kind {
            Kind::Binary => {
                if !self.is_inlined_logical(right) {
                    return true;
                }
            }
            Kind::Sequence => return true,
            Kind::Conditional => {
                let test = self.tree.get(right.a);
                if test.kind == Kind::Binary && !self.is_inlined_logical(test) {
                    return true;
                }
            }
            Kind::Class => return right.e != NONE,
            _ => {}
        }
        if has_short_key {
            return false;
        }
        let mut at = id;
        loop {
            let node = self.tree.get(at);
            match node.kind {
                Kind::Unary | Kind::Await | Kind::NonNull => at = node.a,
                Kind::Yield if node.a != NONE => at = node.a,
                Kind::String => return true,
                _ => return self.is_member_chain(at),
            }
        }
    }

    /// Whether a target is reached through an index, as in `a[b].c`.
    fn has_index(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        match node.kind {
            Kind::Index => true,
            Kind::Member | Kind::NonNull => self.has_index(node.a),
            _ => false,
        }
    }

    fn never_breaks_after_operator(&self, right: &Node, id: u32, has_short_key: bool) -> bool {
        match right.kind {
            Kind::Template | Kind::Tagged => return true,
            Kind::Call if self.is_require(right.a) => return true,
            Kind::String if has_short_key => return true,
            _ => {}
        }
        has_short_key && self.is_member_chain(id)
    }

    /// Whether the left side is so rich that it should break before the right side does.
    fn has_complex_left(&self, node: &Node) -> bool {
        match node.kind {
            Kind::Declarator | Kind::Assignment => {
                self.is_complex_pattern(node.a)
                    || node.kind == Kind::Declarator
                        && (self.has_complex_annotation(node.b) || self.is_generic_arrow(node.c))
            }
            Kind::TypeAlias => {
                node.b != NONE
                    && self.tree.count(self.tree.get(node.b).a) > 1
                    && self.tree.list(self.tree.get(node.b).a).any(|parameter| {
                        let parameter = self.tree.get(parameter);
                        parameter.b != NONE || parameter.c != NONE
                    })
            }
            _ => false,
        }
    }

    fn is_generic_arrow(&self, id: u32) -> bool {
        self.is(id, Kind::ArrowFunction) && self.tree.get(self.tree.get(id).a).a != NONE
    }

    fn is_complex_pattern(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        node.kind == Kind::Object
            && self.tree.count(node.a) > 2
            && self.tree.list(node.a).any(|member| {
                let member = self.tree.get(member);
                matches!(member.kind, Kind::Property)
                    || member.kind == Kind::Shorthand && member.b != NONE
            })
    }

    fn has_complex_annotation(&self, id: u32) -> bool {
        let node = match self.tree.nodes.get(id as usize) {
            Some(node) if node.kind == Kind::TypeName && node.b != NONE => node,
            _ => return false,
        };
        let first = self.tree.get(node.b).a;
        self.tree.count(first) > 1
            && self.tree.list(first).any(|argument| {
                matches!(
                    self.kind(argument),
                    Some(Kind::ObjectType | Kind::MappedType | Kind::ConditionalType)
                )
            })
    }
}
