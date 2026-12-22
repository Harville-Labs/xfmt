use super::{
    area::{Area, MAX_WIDTH, STEP, TooWide, Written},
    function::Clause,
    list::{List, Tactic, Trailing},
    overflow::Bracketed,
    pair::Fallback,
    parse::LIST_WIDTH,
    token::Kind,
    tree::{EXTRA, Id, NONE, Shape},
    writer::Writer,
};

/// The widest list of fields that stays on one line in an enum variant.
const VARIANT_WIDTH: usize = 35;

impl Writer<'_> {
    pub(super) fn structure(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let mut kids = self.kids(id);
        let start = self.out.len();
        let open = if node.op == NONE {
            node.end - 1
        } else {
            node.op
        };
        let end = kids
            .first()
            .map_or(open, |&kid| self.tree_node(kid).first)
            .min(open);
        let generics = self.take(&mut kids, Shape::Generics);
        let clause = self.take(&mut kids, Shape::Where);
        let clause = self.full_clause(clause);
        self.named_head(node.head, end, generics, indent, 0)?;
        if !self.comments_before(open).is_empty() {
            return Err(TooWide);
        }
        let snuggles = self.trimmed_last_width(start) == 1;
        if let Some(clause) = clause {
            let place = if snuggles {
                Clause::Beside
            } else {
                Clause::Below
            };
            self.where_clause(clause, start, indent, place, node.op != NONE)?;
        }
        if node.op == NONE {
            self.put(b";");
            return Ok(());
        }
        let brace = if kids.is_empty() { 3 } else { 2 };
        let used = self.last_width(start) + if self.is_multiline(start) { 0 } else { indent };
        let is_below = clause.is_some() && !kids.is_empty() || used + brace > MAX_WIDTH;
        if is_below {
            self.new_line(indent)
        } else {
            self.put(b" ")
        }
        self.fields(kids, node.op, node.end - 1, indent)
    }

    /// Writes the fields of a struct or variant, each on its own line.
    fn fields(&mut self, fields: &[Id], open: u32, close: u32, indent: usize) -> Written {
        self.put(b"{");
        if fields.is_empty() {
            if self.has_comments(open, close) {
                self.close_block(close, indent + STEP, indent, true);
            } else {
                self.put(b"}");
            }
            return Ok(());
        }
        let area = Area::line(indent + STEP).before(1)?;
        self.new_line(area.margin());
        self.list(List {
            items: fields,
            open,
            close,
            area,
            tactic: Tactic::Column,
            trailing: Trailing::InColumn,
            keeps_blanks: true,
            aligns_comments: true,
            ends_line: true,
        })?;
        self.new_line(indent);
        self.put(b"}");
        Ok(())
    }

    pub(super) fn tuple_struct(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let mut kids = self.kids(id);
        let start = self.out.len();
        let end = kids
            .first()
            .map_or(node.op, |&kid| self.tree_node(kid).first)
            .min(node.op);
        let generics = self.take(&mut kids, Shape::Generics);
        let mut clause = None;
        if let Some((&last, rest)) = kids.split_last()
            && self.tree_node(last).shape == Shape::Where
        {
            clause = self.full_clause(Some(last));
            kids = rest;
        }
        if generics.is_none() && kids.is_empty() && clause.is_none() {
            self.flat(node.head, node.end);
            return Ok(());
        }
        self.named_head(node.head, end, generics, indent, 0)?;
        let mut close = node.op + 1;
        if let Some(&last) = kids.last() {
            close = self.tree_node(last).end;
        }
        if self.token(close).kind == Kind::Comma {
            close += 1;
        }
        let list = Bracketed {
            items: kids,
            open: node.op,
            close,
            from: start,
            limit: LIST_WIDTH,
            trailing: Trailing::InColumn,
            message: None,
            is_code: false,
            brackets: None,
        };
        self.bracketed(list, Area::line(indent).before(1)?)?;
        if let Some(clause) = clause {
            self.where_clause(clause, start, indent, Clause::Below, false)?;
        }
        self.put(b";");
        Ok(())
    }

    pub(super) fn enumeration(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let mut kids = self.kids(id);
        let start = self.out.len();
        let end = kids
            .first()
            .map_or(node.op, |&kid| self.tree_node(kid).first)
            .min(node.op);
        let generics = self.take(&mut kids, Shape::Generics);
        let clause = self.take(&mut kids, Shape::Where);
        let clause = self.full_clause(clause);
        self.named_head(node.head, end, generics, indent, 0)?;
        if !self.comments_before(node.op).is_empty() {
            return Err(TooWide);
        }
        let snuggles = self.trimmed_last_width(start) == 1;
        if let Some(clause) = clause {
            let place = if snuggles {
                Clause::Beside
            } else {
                Clause::Below
            };
            self.where_clause(clause, start, indent, place, true)?;
        }
        let is_below = clause.is_some() && !kids.is_empty();
        if is_below {
            self.new_line(indent)
        } else {
            self.put(b" ")
        }
        if kids.is_empty() {
            return self.fields(kids, node.op, node.end - 1, indent);
        }
        let outer = std::mem::replace(&mut self.variant_width, VARIANT_WIDTH);
        if self.has_mixed_variants(kids, indent) {
            self.variant_width = 0;
        }
        let written = self.fields(kids, node.op, node.end - 1, indent);
        self.variant_width = outer;
        written
    }

    /// Whether some variants span lines and some do not.
    fn has_mixed_variants(&mut self, variants: &[Id], indent: usize) -> bool {
        let has_fields = |&id: &Id| {
            let node = self.tree_node(id);
            node.shape == Shape::Variant && node.op != NONE
        };
        if !variants.iter().any(has_fields) {
            return false;
        }
        let area = Area {
            width: MAX_WIDTH.saturating_sub(indent + STEP + 1),
            ..Area::line(indent + STEP)
        };
        let mut has_long = false;
        let mut has_short = false;
        for &id in variants {
            let node = self.tree_node(id);
            let is_long = if node.first != node.head {
                true
            } else {
                let start = self.point();
                let is_written = self.node(id, area).is_ok();
                let is_multiline = self.is_multiline(start.at);
                self.back(start);
                is_written && is_multiline
            };
            has_long |= is_long;
            has_short |= !is_long;
        }
        has_long && has_short
    }

    pub(super) fn variant(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let mut fields = self.kids(id);
        let start = self.out.len();
        let mut value = None;
        if node.has(EXTRA) {
            let (&last, rest) = fields.split_last().ok_or(TooWide)?;
            value = Some(last);
            fields = rest;
        }
        let end = value.map_or(node.end, |value| self.tree_node(value).first - 1);
        let name_end = if node.op == NONE { end } else { node.op };
        self.flat(node.head, name_end);
        if node.shape == Shape::TupleVariant {
            let list = Bracketed {
                items: fields,
                open: node.op,
                close: end - 1,
                from: start,
                limit: LIST_WIDTH,
                trailing: Trailing::InColumn,
                message: None,
                is_code: false,
                brackets: None,
            };
            self.bracketed(list, Area::line(area.margin()).before(1)?)?;
        } else if node.op != NONE {
            self.put(b" ");
            self.variant_fields(fields, node.op, end - 1, start, area)?;
        }
        if let Some(value) = value {
            self.put(b" =");
            self.right_side_or(value, start, area, Fallback::Overflow)?;
        }
        Ok(())
    }

    fn variant_fields(
        &mut self,
        fields: &[Id],
        open: u32,
        close: u32,
        start: usize,
        area: Area,
    ) -> Written {
        let used = self.last_width(start) + 1 + 3 + area.margin();
        let limit = self.variant_width.min(MAX_WIDTH.saturating_sub(used));
        let list = List {
            items: fields,
            open,
            close,
            area: Area::line(area.margin() + STEP).before(1)?,
            tactic: Tactic::Row,
            trailing: Trailing::Never,
            keeps_blanks: true,
            aligns_comments: true,
            ends_line: true,
        };
        let is_row = limit > 0
            && !fields.is_empty()
            && !self.has_line_comments(open, close)
            && self.row_width(list, limit).is_some();
        if is_row {
            self.put(b"{ ");
            self.list(list)?;
            self.put(b" }");
            return Ok(());
        }
        self.fields(fields, open, close, area.margin())
    }

    pub(super) fn field_definition(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        if kids.len() > 1 {
            return Err(TooWide);
        }
        let from = self.out.len();
        let first = self.tree_node(kids[0]).first;
        self.flat(node.head, first);
        if node.op != NONE {
            return self.right_side(kids[0], from, area);
        }
        if first > node.head {
            self.put(b" ");
        }
        let used = self.columns(&self.out[from..]);
        self.node(kids[0], area.after(used)?)
    }
}
