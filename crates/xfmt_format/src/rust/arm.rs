use super::{
    area::{Area, STEP, TooWide, Written},
    tree::{EXTRA, IN_MACRO, Id, Shape},
    writer::Writer,
};

impl Writer<'_> {
    pub(super) fn arm(&mut self, id: Id, area: Area, is_last: bool) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let (pattern, body) = (kids[0], kids[kids.len() - 1]);
        if node.first != node.head {
            self.attributes(node.first, node.head, area.margin())?;
        }
        let start = self.out.len();
        self.node(pattern, area.before(5)?)?;
        let mut forbids_line = self.has_attributes(body);
        if node.has(EXTRA) {
            let from = self.out.len();
            self.guard(kids[1], start, area)?;
            forbids_line |= self.is_multiline(from);
        }
        if !self.comments_before(node.op).is_empty() {
            return Err(TooWide);
        }
        self.put(b" =>");
        let has_notes = !self.comments_before(self.tree_node(body).first).is_empty();
        if has_notes {
            return Err(TooWide);
        }
        self.arm_body(body, start, area, is_last, forbids_line)
    }

    fn guard(&mut self, guard: Id, start: usize, area: Area) -> Written {
        if !self
            .comments_before(self.tree_node(guard).first - 1)
            .is_empty()
        {
            return Err(TooWide);
        }
        let width = self.trimmed_last_width(start);
        let starts_line = self.is_multiline(start) && width > STEP;
        let beside = area.after(width + 4).and_then(|area| area.before(5));
        let is_beside = !starts_line
            && beside.is_ok_and(|beside| {
                self.attempt(|writer| {
                    writer.put(b" if ");
                    let from = writer.out.len();
                    writer.node(guard, beside)?;
                    let is_fine = !writer.is_multiline(from) || width <= STEP;
                    if is_fine { Ok(()) } else { Err(TooWide) }
                })
            });
        if is_beside {
            return Ok(());
        }
        let nested = Area::line(area.deeper().margin());
        self.new_line(nested.margin());
        self.put(b"if ");
        self.node(guard, nested.after(3)?.before(5)?)
    }

    /// Takes away the braces that an arm does not need. Returns the body, and whether it can
    /// start on the line of the pattern when it spans lines.
    fn flattened(&mut self, body: Id, area: Option<Area>) -> (bool, Id) {
        let node = self.tree_node(body);
        let can_flatten =
            self.is_plain_block(node) && !node.has(IN_MACRO) && node.first == node.head;
        let inner = if can_flatten {
            self.lone_expression(body)
        } else {
            None
        };
        let Some(inner) = inner else {
            return (self.can_extend(body), body);
        };
        let shape = self.tree_node(inner).shape;
        if shape == Shape::Macro {
            return (false, body);
        }
        if shape == Shape::Block {
            return self.flattened(inner, None);
        }
        if area.is_some_and(|area| self.condition_breaks(inner, area)) {
            return (false, body);
        }
        (self.can_extend(inner), inner)
    }

    fn can_extend(&self, body: Id) -> bool {
        let mut body = body;
        loop {
            let shape = self.tree_node(body).shape;
            let next = if shape == Shape::Index {
                Some(self.kids(body)[0])
            } else {
                self.peel(body)
            };
            let Some(next) = next else {
                return match shape {
                    Shape::Loop
                    | Shape::Match
                    | Shape::Block
                    | Shape::Closure
                    | Shape::Array
                    | Shape::Call
                    | Shape::Macro
                    | Shape::StructLiteral
                    | Shape::Tuple => true,
                    Shape::Chain => self.is_method_call(body),
                    _ => false,
                };
            };
            body = next;
        }
    }

    fn arm_body(
        &mut self,
        body: Id,
        start: usize,
        area: Area,
        is_last: bool,
        forbids_line: bool,
    ) -> Written {
        let _ = is_last;
        let used = self.advance(start, area) + 1;
        let room = area.after(used).and_then(|area| area.before(2)).ok();
        let (extends, body) = self.flattened(body, room);
        let node = self.tree_node(body);
        let is_block = node.shape == Shape::Block;
        let is_plain = self.is_plain_block(node)
            || is_block && self.token(node.head).kind == super::token::Kind::Lifetime;
        let comma: &[u8] = if is_plain { b"" } else { b"," };
        let head = self.point();
        let beside = area.after(used).and_then(|area| area.before(comma.len()));
        let beside = if forbids_line { Err(TooWide) } else { beside };
        let mut is_beside = false;
        if let Ok(beside) = beside {
            self.put(b" ");
            let content = self.out.len();
            is_beside = self.value(body, beside, false).is_ok();
            let is_row =
                !self.is_multiline(content) && self.columns(&self.out[content..]) <= beside.width;
            if is_beside && (is_block || is_row) {
                self.put(comma);
                return Ok(());
            }
            if is_beside && extends && self.keeps_first_line(body, content) {
                self.put(comma);
                return Ok(());
            }
        }
        let content = head.at + 1;
        let (breaks, ends) = if is_beside {
            (self.breaks(content), self.first_line_end(content))
        } else {
            (0, None)
        };
        let fits =
            is_beside && beside.is_ok_and(|beside| self.first_width(content) <= beside.width);
        let is_multiline = is_beside && self.is_multiline(content);
        let overflowed = self.cut(head);
        let is_empty = self.is_empty_block(body);
        let indent = if !is_block || is_empty {
            area.deeper().margin()
        } else {
            area.margin()
        };
        let has_braces = !is_block && !node.has(IN_MACRO);
        if has_braces {
            self.put(if forbids_line { b"" } else { b" {" });
            if forbids_line {
                self.new_line(area.margin());
                self.put(b"{");
            }
        }
        self.new_line(indent);
        let content = self.out.len();
        let is_below = self.value(body, Area::line(indent), false).is_ok();
        let keeps_beside = if !is_beside {
            if !is_below {
                return Err(TooWide);
            }
            false
        } else {
            let is_better = is_below && self.is_better_below(content, breaks, ends);
            !is_better && (extends && fits || !is_below || !is_multiline)
        };
        if keeps_beside {
            self.back(head);
            self.paste(&overflowed);
            self.put(comma);
            return Ok(());
        }
        if has_braces {
            if self.leaves_block(body) {
                self.put(b";");
            }
            self.new_line(area.margin());
            self.put(b"}");
        } else {
            self.put(comma);
        }
        Ok(())
    }

    /// Whether the body would have the same first line and the same shape one level deeper.
    fn keeps_first_line(&self, body: Id, content: usize) -> bool {
        let shape = self.tree_node(self.peeled(body)).shape;
        matches!(shape, Shape::Match | Shape::Loop) && self.first_line_ends_with(content, b'{')
    }
}
