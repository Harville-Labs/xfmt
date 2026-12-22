use super::{
    area::{Area, TooWide, Written},
    list::{List, Tactic, Trailing},
    token::Kind,
    tree::{EXTRA, IN_MACRO, Id, Shape},
    writer::Writer,
};

/// The most lines a condition or loop can take as a block and still be tried without braces.
const SHORT_BLOCK: usize = 7;

impl Writer<'_> {
    pub(super) fn closure(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let body = kids[kids.len() - 1];
        let start = self.point();
        self.closure_head(id, area)?;
        let inner = area.after(self.last_width(start.at) + 1)?;
        let is_plain = self.tree_node(body).shape == Shape::Block;
        if !is_plain {
            if self.attempt(|writer| writer.closure_value(body, inner)) {
                return Ok(());
            }
            return self.closure_block(body, inner);
        }
        if self.is_empty_block(body) {
            self.put(b" ");
            return self.node(body, area);
        }
        if !node.has(EXTRA | IN_MACRO) {
            let value = self.unbraced_body(body, start.at);
            let is_written = self.attempt(|writer| {
                if writer.needs_braces(value) {
                    writer.closure_block(value, area)
                } else {
                    writer.closure_value(value, inner)
                }
            });
            if is_written {
                return Ok(());
            }
        }
        self.put(b" ");
        self.node(body, inner)
    }

    /// Writes everything up to the body, without a space after it.
    fn closure_head(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let mut parameters = &kids[..kids.len() - 1];
        let output = if node.has(EXTRA) {
            parameters.split_off_last().copied()
        } else {
            None
        };
        let binder = parameters
            .first()
            .is_some_and(|&first| self.tree_node(first).shape == Shape::Generics);
        if binder {
            parameters = &parameters[1..];
        }
        let is_empty = self.token(node.op).kind == Kind::OrOr;
        let open = if is_empty {
            node.op
        } else {
            let first = parameters
                .first()
                .map_or(node.op, |&first| self.tree_node(first).first);
            first - 1
        };
        let start = self.out.len();
        self.flat(node.head, open + 1);
        let head = self.out.len() - start - usize::from(!is_empty);
        let inner = area.after(head)?.before(4)?.after(1)?;
        let inner = Area {
            align: inner.offset,
            ..inner
        };
        let output_width = output.map_or(0, |output| {
            let output = self.tree_node(output);
            self.width(output.first - 1, output.end)
        });
        let row = List {
            items: parameters,
            open,
            close: node.op,
            area: inner,
            tactic: Tactic::Row,
            trailing: Trailing::Never,
            keeps_blanks: true,
            aligns_comments: true,
            ends_line: false,
        };
        if !parameters.is_empty() {
            let limit = (inner.width + 1).saturating_sub(output_width + 1);
            let has_line_notes = self.has_comments(open, node.op);
            let fits = !has_line_notes && self.row_width(row, limit).is_some();
            if fits {
                let area = inner.before(output_width + 1)?;
                self.list(List { area, ..row })?;
            } else {
                self.list(List {
                    tactic: Tactic::Column,
                    ..row
                })?;
            }
        }
        if !is_empty {
            self.put(b"|");
        }
        if let Some(output) = output {
            if self.is_multiline(start) {
                self.new_line(inner.margin());
            } else {
                self.put(b" ");
            }
            self.put(b"-> ");
            self.node(output, inner.after(3)?)?;
        }
        Ok(())
    }

    /// Takes away the braces around a lone expression, as deep as they go.
    fn unbraced_body(&self, body: Id, start: usize) -> Id {
        let mut body = body;
        while !self.is_multiline(start)
            && self.is_plain_block(self.tree_node(body))
            && let Some(inner) = self.lone_expression(body)
        {
            body = inner;
        }
        body
    }

    /// Whether the body is one that always goes in braces.
    fn needs_braces(&self, body: Id) -> bool {
        if self.tree_node(body).has(IN_MACRO) {
            return false;
        }
        let body = self.peeled(body);
        matches!(
            self.tree_node(body).shape,
            Shape::If | Shape::While | Shape::For | Shape::Loop
        )
    }

    /// Writes the body without braces around it. Only code that ends in a block may span lines.
    fn closure_value(&mut self, body: Id, area: Area) -> Written {
        self.put(b" ");
        let start = self.out.len();
        self.node(body, area)?;
        if !self.is_multiline(start) || self.tree_node(body).has(IN_MACRO) {
            return Ok(());
        }
        let inner = self.peeled(body);
        let may_break = matches!(
            self.tree_node(inner).shape,
            Shape::Match | Shape::Block | Shape::Loop | Shape::StructLiteral
        );
        if may_break { Ok(()) } else { Err(TooWide) }
    }

    /// Writes the body with braces that the source does not have.
    fn closure_block(&mut self, body: Id, area: Area) -> Written {
        if self.tree_node(body).has(IN_MACRO) {
            return Err(TooWide);
        }
        let mut root = body;
        while self.tree_node(root).shape == Shape::Chain {
            root = self.kids(root)[0];
        }
        let leftmost = self.leftmost(root);
        if leftmost != root && self.ends_statement(leftmost) {
            return Err(TooWide);
        }
        self.put(b" ");
        self.braced(body, area.margin())
    }

    /// Writes a closure that is the last argument of a call.
    pub(super) fn last_closure(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let mut body = kids[kids.len() - 1];
        if !node.has(IN_MACRO)
            && self.is_plain_block(self.tree_node(body))
            && let Some(inner) = self.lone_expression(body)
        {
            body = inner;
        }
        let start = self.point();
        self.closure_head(id, area)?;
        if self.is_multiline(start.at) {
            return Err(TooWide);
        }
        let inner = area.after(self.last_width(start.at) + 1)?;
        if self.needs_braces(body) {
            let head = self.point();
            self.closure_block(body, inner)?;
            if node.has(EXTRA) || self.breaks(start.at) + 1 > SHORT_BLOCK {
                return Ok(());
            }
            let block = self.cut(head);
            let is_short = self.attempt(|writer| {
                writer.closure_value(body, area)?;
                if writer.is_multiline(head.at) {
                    Err(TooWide)
                } else {
                    Ok(())
                }
            });
            if !is_short {
                self.paste(&block);
            }
            return Ok(());
        }
        if !node.has(IN_MACRO) && self.condition_breaks(body, inner) {
            return self.closure_block(body, inner);
        }
        self.back(start);
        self.closure(id, area)
    }
}
