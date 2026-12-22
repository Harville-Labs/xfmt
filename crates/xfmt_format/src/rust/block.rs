use super::{
    area::{Area, STEP, TooWide, Written},
    token::Kind,
    tree::{EXTRA, IN_MACRO, Id, NONE, SPLIT, Shape},
    writer::Writer,
};

/// The widest `let a = b else { c };` that stays on one line.
const LET_ELSE_WIDTH: usize = 50;

impl Writer<'_> {
    /// Writes a block, on one line if it holds one short expression.
    pub(super) fn block(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        if self.lone_expression(id).is_some() && self.node_width(node) <= area.width + 8 {
            let is_row = self.attempt(|writer| writer.block_in_row(id, area));
            if is_row {
                return Ok(());
            }
        }
        self.block_in_lines(id, area)
    }

    fn block_in_row(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let value = self.lone_expression(id).ok_or(TooWide)?;
        let start = self.out.len();
        self.block_prefix(id);
        self.put(b"{ ");
        self.node(
            value,
            area.after(self.columns(&self.out[start..]))?.before(2)?,
        )?;
        self.put(b" }");
        let width = self.columns(&self.out[start..]);
        if self.is_multiline(start) || width > area.width || node.op == NONE {
            return Err(TooWide);
        }
        Ok(())
    }

    fn block_prefix(&mut self, id: Id) {
        let node = self.tree_node(id);
        if node.op > node.head {
            self.flat(node.head, node.op);
            self.put(b" ");
        }
    }

    /// Writes a block with each statement on its own line.
    pub(super) fn block_in_lines(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let close = node.end - 1;
        let margin = area.margin();
        self.block_prefix(id);
        let statements = self.kids(id);
        let is_empty = |&id: &Id| self.tree_node(id).shape == Shape::Empty;
        if statements.iter().all(is_empty) {
            return self.empty_block(node.op, close, area);
        }
        if let Some(piece) = self.memory.recall(id, margin).cloned() {
            self.paste(&piece);
            return Ok(());
        }
        self.spend(16)?;
        let start = self.point();
        self.put(b"{");
        let outer = std::mem::replace(&mut self.one_line_chain, false);
        let written = self.statements(statements, margin + STEP);
        self.one_line_chain = outer;
        written?;
        self.close_block(close, margin + STEP, margin, false);
        if self.memory.wants(id, margin) {
            let piece = self.copy(start);
            self.memory.keep(id, margin, piece);
        }
        Ok(())
    }

    fn empty_block(&mut self, open: u32, close: u32, area: Area) -> Written {
        let (from, to) = (self.token(open).comments, self.token(close).comments);
        let comments = &self.comments[from as usize..to as usize];
        self.put(b"{");
        let first = comments.first();
        if let (1, Some(&comment)) = (comments.len(), first) {
            let text = comment.text(self.source);
            let is_short =
                comment.is_block && !text.contains(&b'\n') && self.columns(text) + 4 <= area.width;
            if is_short {
                self.put(b" ");
                self.comment(comment, 0);
                self.put(b" }");
                return Ok(());
            }
        }
        if comments.is_empty() && area.width >= 2 {
            self.put(b"}");
            return Ok(());
        }
        let keeps_line = first.is_some_and(|comment| comment.lines == 0);
        if first.is_some_and(|comment| comment.lines > 1) {
            self.blank_line();
        }
        self.close_block(close, area.margin() + STEP, area.margin(), !keeps_line);
        Ok(())
    }

    pub(super) fn statements(&mut self, statements: &[Id], indent: usize) -> Written {
        let mut opens = true;
        let mut index = 0;
        while let Some(&id) = statements.get(index) {
            let node = self.tree_node(id);
            if node.shape == Shape::Empty {
                let comments = self.comments_before(node.first);
                self.comments_in_lines(comments, indent, opens);
                opens &= comments.is_empty();
                index += 1;
                continue;
            }
            self.lead(node.first, indent, opens);
            opens = false;
            if node.shape == Shape::Import {
                let run = self.run_length(&statements[index..]);
                if run > 1 {
                    self.sorted_run(&statements[index..index + run], indent);
                    index += run;
                    continue;
                }
            }
            self.statement(id, indent, index + 1 == statements.len());
            index += 1;
        }
        Ok(())
    }

    /// Writes a statement, as it is in the source if it cannot be laid out.
    fn statement(&mut self, id: Id, indent: usize, is_last: bool) {
        let node = self.tree_node(id);
        if self.is_skipped(node.first, node.head) {
            self.verbatim(node.first, node.end);
            return;
        }
        let start = self.point();
        let is_written = match node.shape {
            Shape::InnerAttributes => self.attribute_lines(node.first, node.end, indent).is_ok(),
            Shape::ExpressionStatement => self.expression_statement(id, indent, is_last).is_ok(),
            Shape::LetStatement => self.let_statement(id, indent).is_ok(),
            _ => {
                self.item(id, indent);
                return;
            }
        };
        let written = self.commented - start.commented;
        let lost = written != self.comments_within(node.first, node.end);
        if !is_written || lost {
            self.back(start);
            self.verbatim(node.first, node.end);
        }
    }

    pub(super) fn expression_statement(&mut self, id: Id, indent: usize, is_last: bool) -> Written {
        let node = self.tree_node(id);
        let value = self.kids(id)[0];
        let area = Area::line(indent);
        let inner = self.tree_node(value);
        let shape = inner.shape;
        let in_macro = inner.has(IN_MACRO);
        let drops = matches!(shape, Shape::While | Shape::For) && !in_macro;
        let has_semicolon = node.op != NONE && !drops || !in_macro && self.leaves_block(value);
        if node.first != node.head {
            self.attributes(node.first, node.head, indent)?;
        }
        if node.op != NONE && !self.comments_before(node.op).is_empty() {
            return Err(TooWide);
        }
        let area = area.before(usize::from(has_semicolon))?;
        let is_attributed = node.first != node.head && inner.first == inner.head;
        if is_attributed && shape == Shape::Block && !self.is_empty_block(value) {
            self.value_in_lines(value, area)?;
        } else {
            self.value(value, area, is_last && node.op == NONE)?;
        }
        if has_semicolon {
            self.put(b";");
        }
        Ok(())
    }

    /// Writes an expression that stands alone. Only the last one of a block, whose value is
    /// used, can be a block on one line.
    pub(super) fn value(&mut self, id: Id, area: Area, is_used: bool) -> Written {
        let node = self.tree_node(id);
        let is_statement = match node.shape {
            Shape::If => true,
            Shape::Block => {
                let is_labeled = self.token(node.head).kind == Kind::Lifetime;
                (is_labeled || self.is_plain_block(node)) && !self.is_empty_block(id)
            }
            _ => false,
        };
        if is_used || !is_statement || node.first != node.head {
            return self.node(id, area);
        }
        self.value_in_lines(id, area)
    }

    fn value_in_lines(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        self.spend(1)?;
        let start = self.point();
        if node.shape == Shape::If {
            self.if_in_lines(id, area)?;
        } else {
            self.block_in_lines(id, area)?;
        }
        let written = self.commented - start.commented;
        if written != self.comments_within(node.first, node.end) {
            self.back(start);
            self.verbatim(node.first, node.end);
        }
        Ok(())
    }

    fn let_statement(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let area = Area::line(indent);
        if self.fits(node, area) {
            self.flat_node(node);
            return Ok(());
        }
        if node.first != node.head {
            self.attributes(node.first, node.head, indent)?;
        }
        let start = self.out.len();
        let pattern = self.tree_node(kids[0]);
        self.flat(node.head, pattern.first);
        self.put(b" ");
        let used = self.out.len() - start;
        self.node(kids[0], area.after(used)?.before(1)?)?;
        let breaks_pattern = self.is_multiline(start);
        let mut rest = &kids[1..];
        if node.has(EXTRA) {
            self.put(b": ");
            let area = area.after(self.last_width(start))?.before(2)?;
            self.node(rest[0], area)?;
            rest = &rest[1..];
        }
        let Some(&value) = rest.first() else {
            self.put(b";");
            return Ok(());
        };
        self.put(b" =");
        self.right_side(value, start, area.before(1)?)?;
        if node.has(SPLIT) {
            self.let_else(rest[1], start, breaks_pattern, area)?;
        }
        self.put(b";");
        Ok(())
    }

    fn let_else(&mut self, block: Id, start: usize, breaks_pattern: bool, area: Area) -> Written {
        let node = self.tree_node(block);
        let keyword = node.first - 1;
        if !self.comments_before(node.first).is_empty() {
            return Err(TooWide);
        }
        let has_notes = !self.comments_before(keyword).is_empty();
        let mut is_beside = !breaks_pattern && !has_notes;
        if is_beside && !self.is_multiline(start) {
            is_beside = self.columns(&self.out[start..]) + 8 <= area.width;
        } else if is_beside {
            let line = self.last_line(start);
            let indent = line.iter().take_while(|&&byte| byte == b' ').count();
            let ends_in_bracket = matches!(line.last(), Some(b')' | b']' | b'}'));
            is_beside = ends_in_bracket && indent <= area.margin();
        }
        if has_notes {
            self.comments_on_own_lines(keyword, area.margin());
        } else if is_beside {
            self.put(b" ");
        } else {
            self.new_line(area.margin());
        }
        self.put(b"else ");
        if is_beside && !self.is_multiline(start) && self.kids(block).len() <= 1 {
            let limit = LET_ELSE_WIDTH.min(area.width);
            let used = self.columns(&self.out[start..]);
            let is_row = self.attempt(|writer| {
                let from = writer.out.len();
                let room = Area {
                    width: limit,
                    ..area
                }
                .after(used)?
                .before(1)?;
                if writer.kids(block).is_empty() {
                    writer.block_in_lines(block, room)?;
                } else {
                    writer.block_in_row(block, room)?;
                }
                if writer.is_multiline(from) {
                    Err(TooWide)
                } else {
                    Ok(())
                }
            });
            if is_row {
                return Ok(());
            }
        }
        let width = if self.kids(block).is_empty() { 2 } else { 1 };
        self.block_in_lines(block, Area { width, ..area })
    }
}
