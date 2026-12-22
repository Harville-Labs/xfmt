use super::{
    area::{Area, MAX_WIDTH, STEP, TooWide, Written},
    arm::Arms,
    token::Kind,
    tree::{EXTRA, Id, NONE, Shape},
    writer::Writer,
};

/// The widest `if a { b } else { c }` that stays on one line.
const IF_WIDTH: usize = 50;

/// `if`, `while`, `for` or `loop`, up to the block.
#[derive(Clone, Copy)]
struct Head {
    /// The tokens from the label to the keyword.
    first: u32,
    keyword: u32,
    pattern: Option<Id>,
    condition: Option<Id>,
    block: Id,
    /// The `if` follows an `else`.
    is_nested: bool,
}

impl Writer<'_> {
    pub(super) fn control(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        if node.shape == Shape::If {
            return self.if_(id, area);
        }
        let head = self.loop_head(id);
        let start = self.out.len();
        self.head(head, area)?;
        let width = area.width.saturating_sub(self.last_width(start));
        self.block_in_lines(kids[kids.len() - 1], Area { width, ..area })
    }

    fn loop_head(&self, id: Id) -> Head {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let count = kids.len();
        Head {
            first: node.head,
            keyword: node.op,
            pattern: (node.shape == Shape::For).then(|| kids[0]),
            condition: (count > 1).then(|| kids[count - 2]),
            block: kids[count - 1],
            is_nested: false,
        }
    }

    /// Writes the keyword, the condition and the space or line break before the block.
    fn head(&mut self, head: Head, area: Area) -> Written {
        let fresh = Area {
            width: MAX_WIDTH.saturating_sub(area.used()),
            ..area
        };
        let fresh = if head.is_nested {
            fresh.after(7)?
        } else {
            fresh
        };
        self.flat(head.first, head.keyword + 1);
        let offset = self.width(head.first, head.keyword + 1) + 1;
        let block = self.tree_node(head.block).first;
        let Some(condition) = head.condition else {
            if !self.comments_before(block).is_empty() {
                return Err(TooWide);
            }
            self.put(b" ");
            return Ok(());
        };
        let next = self.tree_node(head.pattern.unwrap_or(condition)).first;
        let mut breaks = false;
        if !self.comments_before(next).is_empty() {
            self.comments_on_own_lines(next, area.margin());
            breaks = true;
        } else {
            self.put(b" ");
        }
        let start = self.out.len();
        self.condition(head, condition, fresh, offset)?;
        let is_multiline = self.is_multiline(start);
        let limit = MAX_WIDTH.saturating_sub(fresh.used() + offset + 2);
        let is_wide = is_multiline || self.columns(&self.out[start..]) > limit;
        let indent = self
            .last_line(start)
            .iter()
            .take_while(|&&byte| byte == b' ')
            .count();
        let is_offset = is_multiline && indent > area.used() && !breaks;
        let needs_line = is_wide && (!self.ends_in_closers(start) || is_offset);
        if !self.comments_before(block).is_empty() {
            self.comments_on_own_lines(block, area.margin());
        } else if needs_line {
            self.new_line(area.margin());
        } else {
            self.put(b" ");
        }
        Ok(())
    }

    /// Writes the comments before a token, and leaves the cursor on a new line after them.
    pub(super) fn comments_on_own_lines(&mut self, at: u32, margin: usize) {
        for &comment in self.comments_before(at) {
            self.new_line(margin);
            self.comment(comment, margin);
        }
        self.new_line(margin);
    }

    fn condition(&mut self, head: Head, value: Id, area: Area, offset: usize) -> Written {
        let beside = area.after(offset)?;
        if let Some(pattern) = head.pattern {
            let from = self.out.len();
            self.node(pattern, beside.before(3)?)?;
            self.put(b" in");
            return self.right_side(value, from, beside);
        }
        if self.token(head.keyword).kind == Kind::If {
            return self.node(value, beside);
        }
        if self.attempt(|writer| writer.node(value, beside)) {
            return Ok(());
        }
        let nested = area.nested();
        self.out.pop();
        self.new_line(nested.margin());
        self.node(value, nested)
    }

    /// Whether the condition of the expression spans lines when the expression starts here.
    pub(super) fn condition_breaks(&mut self, id: Id, area: Area) -> bool {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let start = self.point();
        let is_written = match node.shape {
            Shape::Match => {
                let inner = area.after(6).and_then(|area| area.before(2));
                inner.is_ok_and(|inner| self.node(kids[0], inner).is_ok())
            }
            Shape::If => {
                let head = self.if_head(id, 0);
                self.head(head, area).is_ok()
            }
            Shape::While | Shape::For => {
                let head = self.loop_head(id);
                self.head(head, area).is_ok()
            }
            _ => false,
        };
        let breaks = is_written && self.is_multiline(start.at);
        self.back(start);
        breaks
    }

    fn if_head(&self, id: Id, at: usize) -> Head {
        let kids = self.kids(id);
        let keyword = if at == 0 {
            self.tree_node(id).head
        } else {
            self.tree_node(kids[at]).first - 1
        };
        Head {
            first: keyword,
            keyword,
            pattern: None,
            condition: Some(kids[at]),
            block: kids[at + 1],
            is_nested: at > 0,
        }
    }

    fn if_(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        if node.has(EXTRA)
            && kids.len() == 3
            && self.node_width(node) <= IF_WIDTH + 8
            && self.attempt(|writer| writer.if_in_row(kids, area))
        {
            return Ok(());
        }
        self.if_in_lines(id, area)
    }

    pub(super) fn if_in_lines(&mut self, id: Id, area: Area) -> Written {
        let kids = self.kids(id);
        let mut area = area;
        let mut at = 0;
        loop {
            let head = self.if_head(id, at);
            let start = self.out.len();
            self.head(head, area)?;
            let has_else = at + 2 < kids.len();
            let is_tight = has_else || at > 0;
            let width = area.width.saturating_sub(self.last_width(start));
            let width = if is_tight { width.min(1) } else { width };
            self.block_in_lines(head.block, Area { width, ..area })?;
            if !has_else {
                return Ok(());
            }
            at += 2;
            area = Area::line(area.margin());
            let is_last = at + 1 == kids.len();
            let next = self.tree_node(kids[at]).first;
            let keyword = if is_last { next - 1 } else { next - 2 };
            if self.comments_before(keyword).is_empty() {
                self.put(b" ");
            } else {
                self.comments_on_own_lines(keyword, area.margin());
            }
            self.put(b"else");
            if self.comments_before(keyword + 1).is_empty() {
                self.put(b" ");
            } else {
                self.comments_on_own_lines(keyword + 1, area.margin());
            }
            if is_last {
                return self.block_in_lines(kids[at], Area { width: 1, ..area });
            }
        }
    }

    /// Writes `if a { b } else { c }` on one line if it is short.
    fn if_in_row(&mut self, kids: &[Id], area: Area) -> Written {
        let (Some(yes), Some(no)) = (self.lone_expression(kids[1]), self.lone_expression(kids[2]))
        else {
            return Err(TooWide);
        };
        let start = self.out.len();
        let line = Area {
            width: IF_WIDTH.min(area.width),
            ..area
        };
        let parts: [(&[u8], Id); 3] = [(b"if ", kids[0]), (b" { ", yes), (b" } else { ", no)];
        for (text, part) in parts {
            self.put(text);
            self.node(part, line.after(self.out.len() - start)?)?;
            if self.is_multiline(start) {
                return Err(TooWide);
            }
        }
        self.put(b" }");
        if self.columns(&self.out[start..]) > line.width {
            Err(TooWide)
        } else {
            Ok(())
        }
    }

    pub(super) fn match_(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let (value, mut arms) = kids.split_first().ok_or(TooWide)?;
        let start = self.out.len();
        self.put(b"match ");
        let content = self.out.len();
        let fresh = Area {
            width: MAX_WIDTH.saturating_sub(area.used()),
            ..area
        }
        .after(6)?;
        self.node(*value, fresh)?;
        let is_multiline = self.is_multiline(content);
        let is_wide = is_multiline || self.columns(&self.out[content..]) + 2 > fresh.width;
        if is_wide && !self.ends_in_closers(start) {
            self.new_line(area.margin());
        } else {
            self.put(b" ");
        }
        let close = node.end - 1;
        if arms.is_empty() {
            if self.has_comments(node.op, close) {
                return Err(TooWide);
            }
            self.put(b"{}");
            return Ok(());
        }
        self.put(b"{");
        let nested = area.nested();
        let margin = nested.margin();
        if self.tree_node(arms[0]).shape == Shape::InnerAttributes {
            let attributes = self.tree_node(arms[0]);
            self.new_line(margin);
            self.attribute_lines(attributes.first, attributes.end, margin)?;
            arms = &arms[1..];
        }
        let mut group = None;
        for (index, &arm) in arms.iter().enumerate() {
            let first = self.tree_node(arm).first;
            self.lead(first, margin, index == 0);
            let start = self.point();
            if self.arm(arm, nested).is_err() {
                self.back(start);
                return Err(TooWide);
            }
            let arms = Arms {
                items: arms,
                close,
                area: nested,
            };
            self.align_arm_comment(arms, index, start.at, &mut group);
        }
        self.close_block(close, margin, area.margin(), false);
        Ok(())
    }

    /// Writes an expression in braces, on a line of its own.
    pub(super) fn braced(&mut self, body: Id, margin: usize) -> Written {
        self.put(b"{");
        self.new_line(margin + STEP);
        let start = self.point();
        let line = Area::line(margin + STEP).before(usize::from(self.leaves_block(body)))?;
        if self.value(body, line, true).is_err() {
            return Err(TooWide);
        }
        if self.leaves_block(body) && self.out.len() > start.at {
            self.put(b";");
        }
        self.new_line(margin);
        self.put(b"}");
        Ok(())
    }

    /// Whether the expression is `return`, `break` or `continue`, which get a semicolon.
    pub(super) fn leaves_block(&self, id: Id) -> bool {
        let node = self.tree_node(id);
        node.op == NONE
            && matches!(node.shape, Shape::Prefix | Shape::Leaf)
            && matches!(
                self.token(node.head).kind,
                Kind::Return | Kind::Break | Kind::Continue
            )
    }
}
