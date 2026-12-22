use super::{
    area::{Area, STEP, TooWide, Written},
    function::Clause,
    token::Kind,
    tree::{EXTRA, Id, NONE, Node, Shape},
    writer::Writer,
};

impl Writer<'_> {
    /// Writes items one below the other, and sorts runs of imports and modules.
    pub(super) fn items(&mut self, items: &[Id], indent: usize, opens: bool) {
        let mut opens = opens;
        let mut at = 0;
        while at < items.len() {
            let node = self.tree_node(items[at]);
            if node.shape == Shape::Empty {
                let comments = self.unwritten_comments(node.first);
                self.comments_in_lines(comments, indent, opens);
                opens &= comments.is_empty();
                at += 1;
                continue;
            }
            self.lead(node.first, indent, opens);
            opens = false;
            let run = self.run_length(&items[at..]);
            if run > 1 {
                self.sorted_run(&items[at..at + run], indent);
                at += run;
            } else {
                self.item(items[at], indent);
                at += 1;
            }
        }
    }

    /// Writes an item, as it is in the source if it cannot be laid out.
    pub(super) fn item(&mut self, id: Id, indent: usize) {
        let node = self.tree_node(id);
        if self.is_skipped(node.first, node.head) {
            self.verbatim(node.first, node.end);
            return;
        }
        let is_written = self.writes_all(node, |writer| writer.item_apart(id, indent));
        let has_attributes = node.first != node.head;
        let keeps_head = !is_written
            && has_attributes
            && self.writes_all(node, |writer| {
                writer.attributes(node.first, node.head, indent)?;
                writer.verbatim(node.head, node.end);
                Ok(())
            });
        if !is_written && !keeps_head {
            self.verbatim(node.first, node.end);
        }
    }

    /// Writes a node, and takes it back if that fails or misses a comment.
    fn writes_all(&mut self, node: Node, write: impl FnOnce(&mut Self) -> Written) -> bool {
        let before = self.commented;
        self.attempt(|writer| {
            write(writer)?;
            if writer.commented - before == writer.comments_within(node.first, node.end) {
                Ok(())
            } else {
                Err(TooWide)
            }
        })
    }

    fn item_apart(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        if node.first != node.head {
            self.attributes(node.first, node.head, indent)?;
        }
        let line = Area::line(indent);
        if self.width(node.head, node.end) <= line.width
            && matches!(node.shape, Shape::Static | Shape::TypeAlias)
            && self
                .kids(id)
                .iter()
                .all(|&kid| self.tree_node(kid).has(super::tree::FLAT))
            && self.comments_within(node.head, node.end) == 0
        {
            self.flat(node.head, node.end);
            return Ok(());
        }
        match node.shape {
            Shape::Function => self.function(id, indent),
            Shape::Struct => self.structure(id, indent),
            Shape::TupleStruct => self.tuple_struct(id, indent),
            Shape::Enum => self.enumeration(id, indent),
            Shape::Impl => self.implementation(id, indent),
            Shape::Trait => self.trait_(id, indent),
            Shape::Module | Shape::ForeignModule => self.module(id, indent),
            Shape::Import => self.import(id, indent),
            Shape::Static => self.constant(id, indent),
            Shape::TypeAlias => self.type_alias(id, indent),
            Shape::ExpressionStatement => {
                let is_attributed = node.first != node.head;
                self.item_macro(id, indent, is_attributed)
            }
            Shape::ExternCrate => {
                self.flat(node.head, node.end);
                Ok(())
            }
            Shape::MacroRules => self.macro_rules(id, indent),
            _ => {
                self.verbatim(node.head, node.end);
                Ok(())
            }
        }
    }

    fn item_macro(&mut self, id: Id, indent: usize, _: bool) -> Written {
        let node = self.tree_node(id);
        let call = self.kids(id)[0];
        self.node(call, Area::line(indent).before(1)?)?;
        if node.op != NONE {
            self.put(b";");
        }
        Ok(())
    }

    /// Writes the braces of an item and the items in them.
    pub(super) fn body(&mut self, items: &[Id], open: u32, close: u32, indent: usize) -> Written {
        self.put(b"{");
        let mut items = items;
        let mut opens = true;
        if let Some(&first) = items.first()
            && self.tree_node(first).shape == Shape::InnerAttributes
        {
            let node = self.tree_node(first);
            self.lead(node.first, indent + STEP, true);
            self.attribute_lines(node.first, node.end, indent + STEP)?;
            items = &items[1..];
            opens = false;
        }
        self.items(items, indent + STEP, opens);
        if items.is_empty() && opens && !self.has_comments(open, close) {
            self.put(b"}");
            return Ok(());
        }
        let comments = self.unwritten_comments(close);
        self.comments_in_lines(comments, indent + STEP, items.is_empty() && opens);
        self.new_line(indent);
        self.put(b"}");
        Ok(())
    }

    fn module(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        if node.op == NONE {
            self.flat(node.head, node.end);
            return Ok(());
        }
        if !self.comments_before(node.op).is_empty() {
            return Err(TooWide);
        }
        self.qualifiers(node.head, node.op);
        self.put(b" ");
        self.module_body(id, indent)
    }

    /// Writes the braces of a module, which may start with a blank line.
    fn module_body(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let close = node.end - 1;
        let start = self.out.len();
        self.body(self.kids(id), node.op, close, indent)?;
        if !self.is_multiline(start) {
            return Ok(());
        }
        let first = self.token(node.op + 1);
        let lines = self.comments_before(node.op + 1).first();
        if lines.map_or(first.lines, |comment| comment.lines) > 1 {
            self.insert_blank(start + 1);
        }
        if node.shape == Shape::ForeignModule && self.token(close).lines > 1 {
            self.insert_blank(self.line_start() - 1);
        }
        Ok(())
    }

    /// Leaves out a `:` with no bounds after it.
    pub(super) fn header_end(&self, first: u32, end: u32) -> u32 {
        let has_colon = end > first && self.token(end - 1).kind == Kind::Colon;
        if has_colon { end - 1 } else { end }
    }

    /// Writes the tokens up to the name of an item, then its generic parameters.
    pub(super) fn named_head(
        &mut self,
        first: u32,
        end: u32,
        generics: Option<Id>,
        indent: usize,
        reserved: usize,
    ) -> Written {
        let start = self.out.len();
        self.qualifiers(first, end);
        if let Some(generics) = generics {
            let used = self.columns(&self.out[start..]);
            let name = self.columns(self.text(end - 1));
            let area = Area::line(indent).after(used - name)?.before(reserved)?;
            self.generics_after(generics, self.out.len() - self.text(end - 1).len(), area)?;
        }
        Ok(())
    }

    fn constant(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let mut kids = self.kids(id);
        let start = self.out.len();
        let line = Area::line(indent);
        let value = if node.has(EXTRA) {
            let (&last, rest) = kids.split_last().ok_or(TooWide)?;
            kids = rest;
            Some(last)
        } else {
            None
        };
        let end = if value.is_some() {
            node.op
        } else {
            node.end - 1
        };
        if let Some(&kind) = kids.first() {
            self.flat(node.head, self.tree_node(kind).first);
            let mut head = node.head..self.tree_node(kind).first;
            if value.is_none() && head.any(|at| self.token(at).kind == Kind::Static) {
                self.right_side(kind, start, line.before(1)?)?;
                self.put(b";");
                return Ok(());
            }
            let used = self.columns(&self.out[start..]) + 1;
            let is_beside = self.attempt(|writer| {
                writer.put(b" ");
                writer.node(kind, line.after(used)?.before(2)?)
            });
            if !is_beside {
                self.new_line(indent + STEP);
                self.node(kind, Area::line(indent + STEP))?;
            }
        } else {
            self.flat(node.head, end);
        }
        if let Some(value) = value {
            self.put(b" =");
            self.right_side(value, start, line.before(1)?)?;
        }
        self.put(b";");
        Ok(())
    }

    fn type_alias(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let mut kids = self.kids(id);
        let start = self.out.len();
        let line = Area::line(indent);
        let limit = if node.op == NONE {
            node.end - 1
        } else {
            node.op
        };
        let end = kids
            .first()
            .map_or(limit, |&kid| self.tree_node(kid).first)
            .min(limit);
        let end = self.header_end(node.head, end);
        let generics = self.take(&mut kids, Shape::Generics);
        self.named_head(node.head, end, generics, indent, 2)?;
        if let Some(&bounds) = kids.first()
            && self.tree_node(bounds).first < limit
            && self.tree_node(bounds).shape == Shape::Bounds
        {
            kids = &kids[1..];
            self.put(b": ");
            self.node(bounds, line.after(self.last_width(start))?)?;
        }
        let mut has_clause = false;
        if let Some(&clause) = kids.first()
            && self.tree_node(clause).shape == Shape::Where
        {
            kids = &kids[1..];
            if !self.kids(clause).is_empty() {
                has_clause = true;
                self.where_clause(clause, start, indent, Clause::Below, node.op != NONE)?;
            }
        }
        if let Some((&kind, rest)) = kids.split_first() {
            let clause = rest.first().copied();
            let clause = clause.filter(|&clause| !self.kids(clause).is_empty());
            if has_clause {
                self.new_line(indent)
            } else if clause.is_some() {
                self.new_line(indent + STEP)
            } else {
                self.put(b" ")
            }
            let from = if has_clause { self.out.len() } else { start };
            self.put(b"=");
            self.right_side(kind, from, line.before(1)?)?;
            if let Some(clause) = clause {
                self.where_clause(clause, start, indent, Clause::Below, false)?;
            }
        }
        self.put(b";");
        Ok(())
    }
}
