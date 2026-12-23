//! Two operands or more with something between them.

use super::{
    area::{Area, TooWide, Written},
    token::{Kind, SPACE},
    tree::{Id, Shape},
    writer::{Point, Writer},
};

/// What to do with a value that fits neither beside what it is assigned to nor below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fallback {
    Fail,
    Overflow,
}

/// What stands between and around two operands.
pub(super) struct Between<'t> {
    pub(super) open: &'t [u8],
    pub(super) infix: &'t [u8],
    pub(super) close: &'t [u8],
    /// Whether the infix starts the second line, and does not end the first.
    pub(super) leads: bool,
}

impl Writer<'_> {
    pub(super) fn pair(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let mut infix = Vec::new();
        let between = match node.shape {
            Shape::Cast => Between {
                open: b"",
                infix: b" as ",
                close: b"",
                leads: true,
            },
            Shape::Repeat => Between {
                open: b"[",
                infix: b"; ",
                close: b"]",
                leads: false,
            },
            Shape::Range => {
                if self.token(node.op).has(SPACE) {
                    infix.push(b' ');
                }
                infix.extend_from_slice(self.text(node.op));
                Between {
                    open: b"",
                    infix: &infix,
                    close: b"",
                    leads: true,
                }
            }
            _ => return Err(TooWide),
        };
        self.pair_of(id, &between, area)
    }

    pub(super) fn pair_of(&mut self, id: Id, between: &Between, area: Area) -> Written {
        let &[left, right] = self.kids(id) else {
            return Err(TooWide);
        };
        let start = self.out.len();
        let infix = between.infix;
        let ending = if between.leads {
            0
        } else {
            infix.trim_ascii_end().len()
        };
        self.put(between.open);
        let overhead = area.used() + between.open.len() + ending;
        let width = self.max_width().saturating_sub(overhead);
        self.node(left, Area { width, ..area })?;
        let middle = self.point();
        let left_width = self.last_width(start);
        let is_short = self.out.len() - start <= self.step();
        let is_beside = self.attempt(|writer| {
            let area = area
                .after(left_width + infix.len())?
                .before(between.close.len())?;
            writer.put(infix);
            let from = writer.out.len();
            writer.node(right, area)?;
            let may_break = is_short || writer.first_line_ends_with(from, b'{');
            let is_fine = !writer.is_multiline(from) || may_break;
            let fits = writer.first_width(from) <= area.width;
            if is_fine && fits {
                Ok(())
            } else {
                Err(TooWide)
            }
        });
        if !is_beside {
            self.back(middle);
            let nested = area.nested().before(area.reserved())?;
            if between.leads {
                self.new_line(nested.margin());
                self.put(infix.trim_ascii_start());
                self.node(right, nested.after(infix.trim_ascii_start().len())?)?;
            } else {
                self.put(infix.trim_ascii_end());
                self.new_line(nested.margin());
                self.node(right, nested)?;
            }
        }
        self.put(between.close);
        Ok(())
    }

    /// The operator between two operands of a run.
    fn operator_between(&self, left: Id, right: Id) -> (u32, u32) {
        (self.tree_node(left).end, self.tree_node(right).first)
    }

    pub(super) fn binary(&mut self, id: Id, area: Area) -> Written {
        let kids = self.kids(id);
        if self.comments_near_operators(kids) {
            return Err(TooWide);
        }
        let start = self.point();
        let is_let = |&kid: &Id| self.tree_node(kid).shape == Shape::Let;
        let has_let = kids.iter().any(is_let);
        let may_join =
            !has_let || kids.len() == 2 && is_let(&kids[1]) && self.is_plain_name(kids[0]);
        if may_join && self.attempt(|writer| writer.operands_in_row(kids, start, area)) {
            return Ok(());
        }
        self.operands_in_column(kids, start, area)
    }

    fn comments_near_operators(&self, kids: &[Id]) -> bool {
        kids.windows(2).any(|pair| {
            let (from, to) = self.operator_between(pair[0], pair[1]);
            self.token(from - 1).comments != self.token(to).comments
        })
    }

    fn is_plain_name(&self, id: Id) -> bool {
        let node = self.tree_node(id);
        match node.shape {
            Shape::Path => node.end - node.first == 1,
            Shape::Literal => self.token(node.head).kind == Kind::Boolean,
            Shape::Paren => self.is_plain_name(self.kids(id)[0]),
            _ => self.peel(id).is_some_and(|inner| self.is_plain_name(inner)),
        }
    }

    fn operands_in_row(&mut self, kids: &[Id], start: Point, area: Area) -> Written {
        let (&last, others) = kids.split_last().ok_or(TooWide)?;
        for (index, &kid) in others.iter().enumerate() {
            let operand = if index == 0 {
                area
            } else {
                self.operand_area(kids, index, area)?
            };
            let node = self.tree_node(kid);
            if self.node_width(node) > area.width + 8 {
                return Err(TooWide);
            }
            self.node(kid, operand)?;
            if self.is_multiline(start.at) || self.out.len() - start.at > area.width * 4 {
                return Err(TooWide);
            }
            let (from, to) = self.operator_between(kid, kids[index + 1]);
            self.put(b" ");
            self.flat(from, to);
            self.put(b" ");
        }
        let prefix = self.out.len() - start.at;
        let tail = self.out.len();
        let last_area = area.block().after(self.last_width(start.at))?;
        self.node(last, last_area)?;
        if self.first_width(start.at) > area.width {
            return Err(TooWide);
        }
        let starts = self.out[tail..].first().copied();
        if self.is_multiline(start.at)
            && starts != Some(b'{')
            && (starts == Some(b'(') || prefix > self.step())
        {
            return Err(TooWide);
        }
        self.stays_inside(start.at, area)
    }

    fn operand_area(&self, kids: &[Id], index: usize, area: Area) -> Written<Area> {
        let (from, to) = self.operator_between(kids[index - 1], kids[index]);
        let operator = self.width(from, to);
        area.nested().before(area.reserved())?.after(operator + 1)
    }

    fn operands_in_column(&mut self, kids: &[Id], start: Point, area: Area) -> Written {
        let nested = area.nested().before(area.reserved())?;
        self.node(kids[0], area)?;
        for index in 1..kids.len() {
            let (from, to) = self.operator_between(kids[index - 1], kids[index]);
            let operator = self.width(from, to);
            let offset = if self.is_multiline(start.at) {
                0
            } else {
                area.used()
            };
            if self.last_width(start.at) + offset <= nested.used() {
                let used = operator + 2 + self.trimmed_last_width(start.at);
                let is_joined = self.attempt(|writer| {
                    writer.put(b" ");
                    writer.flat(from, to);
                    writer.put(b" ");
                    writer.node(kids[index], area.after(used)?)
                });
                if is_joined {
                    continue;
                }
            }
            self.new_line(nested.margin());
            self.flat(from, to);
            self.put(b" ");
            self.node(kids[index], self.operand_area(kids, index, area)?)?;
        }
        Ok(())
    }

    pub(super) fn assignment(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let &[target, value] = self.kids(id) else {
            return Err(TooWide);
        };
        let from = self.out.len();
        let operator = self.width(node.op, self.tree_node(value).first);
        self.node(target, area.before(operator + 1)?)?;
        self.put(b" ");
        self.flat(node.op, self.tree_node(value).first);
        self.right_side(value, from, area)
    }

    pub(super) fn right_side(&mut self, value: Id, from: usize, area: Area) -> Written {
        self.right_side_or(value, from, area, Fallback::Fail)
    }

    /// Writes what follows an `=`, on the same line or on the next. `from` is where the text
    /// before it starts, which is where `area` starts too.
    pub(super) fn right_side_or(
        &mut self,
        value: Id,
        from: usize,
        area: Area,
        fallback: Fallback,
    ) -> Written {
        let node = self.tree_node(value);
        if self
            .comments_before(node.first)
            .iter()
            .any(|comment| !comment.is_block)
        {
            return Err(TooWide);
        }
        let used = if self.is_multiline(from) {
            self.last_width(from)
                .saturating_sub(area.indent + area.align)
        } else {
            self.last_width(from)
        } + 1;
        let beside = area.after(used).unwrap_or(Area {
            width: 0,
            offset: area.offset + used,
            ..area
        });
        let start = self.point();
        self.put(b" ");
        self.block_comments_before(node.first);
        let content = self.out.len();
        let is_beside = self.node(value, beside).is_ok();
        if is_beside {
            let is_multiline = self.is_multiline(content);
            if !is_multiline && self.columns(&self.out[content..]) <= beside.width {
                return Ok(());
            }
            if is_multiline && self.stays_on_line(value, content) {
                return Ok(());
            }
        }
        let (breaks, ends) = (self.breaks(content), self.first_line_end(content));
        let overflowed = self.cut(start);
        let nested = self
            .area(beside.deeper().margin())
            .before(beside.reserved());
        let nested = nested?;
        self.new_line(nested.margin());
        self.block_comments_before(node.first);
        let content = self.out.len();
        let is_below = self.node(value, nested).is_ok();
        if !is_below && !is_beside {
            if fallback == Fallback::Fail {
                return Err(TooWide);
            }
            self.back(start);
            self.put(b" ");
            return self.node(
                value,
                Area {
                    width: usize::MAX / 2,
                    ..beside
                },
            );
        }
        if is_below && !is_beside {
            return Ok(());
        }
        let is_better = is_below
            && self.stays_inside(content, nested).is_ok()
            && self.is_better_below(content, breaks, ends);
        if !is_better {
            self.back(start);
            self.paste(&overflowed);
        }
        Ok(())
    }

    fn block_comments_before(&mut self, at: u32) {
        for &comment in self.comments_before(at) {
            self.comment(comment, 0);
            self.put(b" ");
        }
    }

    pub(super) fn first_line_end(&self, from: usize) -> Option<u8> {
        let ends = |byte: &u8| self.first_line_ends_with(from, *byte);
        b"({[".iter().copied().find(ends)
    }

    /// Whether code on its own line, written since `content`, beats code that starts beside
    /// what comes before it and has this many line breaks.
    pub(super) fn is_better_below(&self, content: usize, breaks: usize, ends: Option<u8>) -> bool {
        !self.is_multiline(content)
            || breaks > self.breaks(content) + 1
            || ends.is_some_and(|end| !self.first_line_ends_with(content, end))
    }

    /// Whether code that ends its first line with `{` is sure to look the same one level deeper.
    fn stays_on_line(&self, value: Id, content: usize) -> bool {
        let inner = self.peeled(value);
        let is_block = match self.tree_node(inner).shape {
            Shape::Match | Shape::Loop | Shape::For | Shape::While => true,
            Shape::Block => self.lone_expression(inner).is_none(),
            _ => false,
        };
        is_block && self.first_line_ends_with(content, b'{')
    }
}
