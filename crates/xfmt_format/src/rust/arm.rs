use super::{
    area::{Area, TooWide, Written},
    list::Beside,
    token::Comment,
    tree::{EXTRA, IN_MACRO, Id, Shape},
    writer::Writer,
};

/// The arms of a `match` and where they go.
#[derive(Clone, Copy)]
pub(super) struct Arms<'t> {
    pub(super) items: &'t [Id],
    pub(super) close: u32,
    pub(super) area: Area,
}

impl<'a> Writer<'a> {
    /// The comments between an arm and what follows. The second value counts those on the line
    /// where the arm ends.
    fn arm_notes(&self, arms: Arms, index: usize) -> (&'a [Comment], usize) {
        let next = arms.items.get(index + 1);
        let next = next.map_or(arms.close, |&next| self.tree_node(next).first);
        let last = self.tree_node(arms.items[index]).end - 1;
        let from = self.token(last).comments as usize;
        let comments = &self.comments[from..self.token(next).comments as usize];
        let beside = comments.iter().take_while(|comment| comment.lines == 0);
        (comments, beside.count())
    }

    /// Writes the spaces that put the comment after an arm in line with those around it.
    pub(super) fn align_arm_comment(
        &mut self,
        arms: Arms,
        index: usize,
        from: usize,
        group: &mut Option<usize>,
    ) {
        let (notes, count) = self.arm_notes(arms, index);
        let Some(&comment) = notes[..count].first() else {
            *group = None;
            return;
        };
        let beside = Beside {
            from,
            width: self.columns(&self.out[from..]),
            comment,
            is_first: index == 0,
            is_last: index + 1 == arms.items.len(),
        };
        let padding = self.comment_padding(beside, group, |writer, overhead| {
            writer.widest_arm(arms, index, beside.width, overhead)
        });
        for _ in 0..padding {
            self.put(b" ");
        }
        let next = arms.items.get(index + 1);
        let next = next.map_or(arms.close, |&next| self.tree_node(next).first);
        let lines = notes
            .get(count)
            .map_or(self.token(next).lines, |note| note.lines);
        if lines > 1 {
            *group = None;
        }
    }

    /// Whether the arm after this one starts a new group of comments.
    fn ends_group(&self, arms: Arms, index: usize) -> bool {
        let (notes, beside) = self.arm_notes(arms, index);
        let next = arms.items.get(index + 1);
        notes.len() > beside
            || next.is_none_or(|&next| self.token(self.tree_node(next).first).lines > 1)
    }

    fn widest_arm(&mut self, arms: Arms, index: usize, width: usize, overhead: usize) -> usize {
        let mut widest = width;
        for next in index + 1..arms.items.len() {
            if self.ends_group(arms, next - 1) || self.arm_notes(arms, next).1 == 0 {
                break;
            }
            let point = self.point();
            let is_written = self.arm(arms.items[next], arms.area).is_ok();
            let is_multiline = self.is_multiline(point.at);
            let width = self.columns(&self.out[point.at..]);
            self.back(point);
            if !is_written || is_multiline || width + overhead > self.max_width() {
                break;
            }
            widest = widest.max(width);
        }
        widest
    }

    pub(super) fn arm(&mut self, id: Id, area: Area) -> Written {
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
        self.arm_body(body, start, area, forbids_line)
    }

    fn guard(&mut self, guard: Id, start: usize, area: Area) -> Written {
        if !self
            .comments_before(self.tree_node(guard).first - 1)
            .is_empty()
        {
            return Err(TooWide);
        }
        let width = self.trimmed_last_width(start);
        let starts_line = self.is_multiline(start) && width > self.step();
        let beside = area.after(width + 4).and_then(|area| area.before(5));
        let is_beside = !starts_line
            && beside.is_ok_and(|beside| {
                self.attempt(|writer| {
                    writer.put(b" if ");
                    let from = writer.out.len();
                    writer.node(guard, beside)?;
                    let is_fine = !writer.is_multiline(from) || width <= writer.step();
                    if is_fine { Ok(()) } else { Err(TooWide) }
                })
            });
        if is_beside {
            return Ok(());
        }
        let nested = self.area(area.deeper().margin());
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

    fn arm_body(&mut self, body: Id, start: usize, area: Area, forbids_line: bool) -> Written {
        let used = self.advance(start, area) + 1;
        let room = area.after(used).and_then(|area| area.before(2)).ok();
        let (extends, body) = self.flattened(body, room);
        let node = self.tree_node(body);
        let is_block = node.shape == Shape::Block;
        let is_plain = self.is_plain_block(node)
            || is_block && self.token(node.head).kind == super::token::Kind::Lifetime;
        let has_comma = if node.has(IN_MACRO) {
            self.token(node.end).kind == super::token::Kind::Comma
        } else {
            !is_plain
        };
        let comma: &[u8] = if has_comma { b"," } else { b"" };
        let head = self.point();
        let reserved = comma.len() + usize::from(self.leaves_block(body));
        let beside = area.after(used).and_then(|area| area.before(reserved));
        if forbids_line && !self.has_attributes(body) && self.is_empty_block(body) {
            self.put(b" {}");
            return Ok(());
        }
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
            let fits = self.first_width(content) <= beside.width;
            if is_beside && extends && fits && self.keeps_first_line(body, content) {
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
        let has_semicolon = has_braces && self.leaves_block(body);
        let below = self.area(indent).before(usize::from(has_semicolon))?;
        let is_below = self.value(body, below, false).is_ok();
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
            if has_semicolon {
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
