use super::{
    area::{Area, MAX_WIDTH, STEP, TooWide, Written},
    function::Clause,
    token::Kind,
    tree::{EXTRA, Id, Shape},
    writer::Writer,
};

impl Writer<'_> {
    /// Splits off the first node if it has this shape.
    pub(super) fn take(&self, items: &mut &[Id], shape: Shape) -> Option<Id> {
        let (&first, rest) = items.split_first()?;
        (self.tree_node(first).shape == shape).then(|| {
            *items = rest;
            first
        })
    }

    /// The clause, unless it is empty.
    pub(super) fn full_clause(&self, clause: Option<Id>) -> Option<Id> {
        clause.filter(|&clause| !self.kids(clause).is_empty())
    }

    pub(super) fn implementation(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let mut kids = self.kids(id);
        let start = self.out.len();
        let generics = self.take(&mut kids, Shape::Generics);
        let mut at = generics.map_or_else(
            || self.tree_node(kids[0]).first,
            |generics| self.tree_node(generics).first,
        );
        let mut keyword = at;
        while self.token(keyword - 1).kind != Kind::Impl {
            keyword -= 1;
        }
        self.qualifiers(node.head, keyword);
        if let Some(generics) = generics {
            let used = indent + self.out.len() - start;
            self.generics_after(generics, self.out.len() - 4, Area::line(used - 4))?;
            if self.is_multiline(start) {
                return self.implementation_below(id, generics, start, indent);
            }
            keyword = self.tree_node(generics).end;
        }
        at = keyword;
        self.implementation_head(kids, at, node.has(EXTRA), start, indent)?;
        self.implementation_body(id, kids, start, indent)
    }

    fn implementation_below(
        &mut self,
        id: Id,
        generics: Id,
        start: usize,
        indent: usize,
    ) -> Written {
        let node = self.tree_node(id);
        let line = self.line_start();
        let kids = &self.kids(id)[1..];
        let at = self.tree_node(generics).end;
        self.implementation_head(kids, at, node.has(EXTRA), line, indent)?;
        self.implementation_body(id, kids, start, indent)
    }

    /// Writes `Trait for Type`.
    fn implementation_head(
        &mut self,
        kids: &[Id],
        at: u32,
        has_trait: bool,
        start: usize,
        indent: usize,
    ) -> Written {
        let end = self.tree_node(kids[usize::from(has_trait)]).end;
        if self.comments_within(at - 1, end) > 0 {
            return Err(TooWide);
        }
        let mut target = kids[0];
        let first = self.tree_node(target).first;
        let column = |writer: &Self| writer.columns(writer.last_line(start));
        let margin = |writer: &Self| {
            if writer.is_multiline(start) || start == writer.line_start() {
                0
            } else {
                indent
            }
        };
        if has_trait {
            let is_beside = self.attempt(|writer| {
                writer.put(b" ");
                writer.flat_between(at, first);
                let used = column(writer) + margin(writer);
                let from = writer.out.len();
                writer.node(target, Area::line(used))?;
                if writer.is_multiline(from) {
                    Err(TooWide)
                } else {
                    Ok(())
                }
            });
            if !is_beside {
                self.new_line(indent + STEP);
                self.flat_between(at, first);
                self.node(target, Area::line(indent + STEP))?;
            }
            target = kids[1];
        }
        let has_clause = kids.iter().any(|&kid| {
            self.tree_node(kid).shape == Shape::Where && { !self.kids(kid).is_empty() }
        });
        let brace = if has_clause { 0 } else { 2 };
        let joiner: &[u8] = if has_trait { b"for " } else { b"" };
        let is_beside = self.attempt(|writer| {
            let used = column(writer) + margin(writer) + 4 * usize::from(has_trait) + brace + 1;
            let width = MAX_WIDTH.checked_sub(used).ok_or(TooWide)?;
            writer.put(b" ");
            writer.put(joiner);
            if !has_trait {
                writer.flat_between(at, first);
            }
            let from = writer.out.len();
            writer.node(
                target,
                Area {
                    width,
                    indent,
                    align: 0,
                    offset: 0,
                },
            )?;
            if writer.is_multiline(from) {
                Err(TooWide)
            } else {
                Ok(())
            }
        });
        if !is_beside {
            self.new_line(indent + STEP);
            self.put(joiner);
            if !has_trait {
                self.flat_between(at, first);
            }
            let width = MAX_WIDTH.saturating_sub(self.last_width(start));
            self.node(
                target,
                Area {
                    width,
                    indent: indent + STEP,
                    align: 0,
                    offset: 0,
                },
            )?;
        }
        Ok(())
    }

    fn implementation_body(&mut self, id: Id, kids: &[Id], start: usize, indent: usize) -> Written {
        let node = self.tree_node(id);
        let close = node.end - 1;
        let mut items = &kids[1 + usize::from(node.has(EXTRA))..];
        let clause = self.take(&mut items, Shape::Where);
        let clause = self.full_clause(clause);
        let is_empty = items.is_empty() && !self.has_comments(node.op, close);
        let head_breaks = self.is_multiline(start);
        if let Some(clause) = clause {
            let is_whole = is_empty && !head_breaks && self.kids(clause).len() == 1;
            let place = if is_whole {
                Clause::Whole
            } else if self.trimmed_last_width(start) == 1 {
                Clause::Beside
            } else {
                Clause::Below
            };
            self.where_clause(clause, start, indent, place, true)?;
        }
        if !self.comments_before(node.op).is_empty() {
            return Err(TooWide);
        }
        let breaks = self.is_multiline(start);
        if breaks {
            self.new_line(indent)
        } else {
            self.put(b" ")
        }
        if is_empty && breaks {
            self.put(b"{");
            self.new_line(indent);
            self.put(b"}");
            return Ok(());
        }
        self.body(items, node.op, close, indent)
    }

    pub(super) fn trait_(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let mut kids = self.kids(id);
        let start = self.out.len();
        let name_end = kids.first().map_or(node.op, |&kid| {
            let kid = self.tree_node(kid);
            if kid.shape == Shape::Bounds {
                kid.first - 1
            } else {
                kid.first
            }
        });
        let name_end = self.header_end(node.head, name_end.min(node.op));
        let generics = self.take(&mut kids, Shape::Generics);
        let bounds = self.take(&mut kids, Shape::Bounds);
        let clause = self.take(&mut kids, Shape::Where);
        let clause = self.full_clause(clause);
        self.named_head(node.head, name_end, generics, indent, 0)?;
        let snuggles = self.trimmed_last_width(start) == 1;
        if let Some(bounds) = bounds {
            let first = self.tree_node(bounds).first;
            if !self.comments_before(first).is_empty()
                || self.comments_within(first, self.tree_node(bounds).end) > 0
            {
                return Err(TooWide);
            }
            self.put(b":");
            self.supertraits(bounds, start, indent)?;
        }
        let close = node.end - 1;
        if let Some(clause) = clause {
            let place = if snuggles {
                Clause::Beside
            } else {
                Clause::Below
            };
            self.where_clause(clause, start, indent, place, true)?;
        }
        if !self.comments_before(node.op).is_empty() {
            return Err(TooWide);
        }
        let is_empty = kids.is_empty() && !self.has_comments(node.op, close);
        let breaks = self.is_multiline(start);
        let is_wide = self.last_width(start) + 2 + if breaks { 0 } else { indent } > MAX_WIDTH;
        if breaks || is_wide {
            self.new_line(indent)
        } else {
            self.put(b" ")
        }
        if is_empty && breaks {
            self.put(b"{");
            self.new_line(indent);
            self.put(b"}");
            return Ok(());
        }
        self.body(kids, node.op, close, indent)
    }

    fn supertraits(&mut self, bounds: Id, start: usize, indent: usize) -> Written {
        let keyword = b"trait ";
        let head = &self.out[start..];
        let name = head.windows(keyword.len()).position(|word| word == keyword);
        let used = self.last_width(start) + name.map_or(0, |name| name + keyword.len());
        let beside = Area::line(indent).after(used + 1);
        let is_beside = beside.is_ok_and(|area| {
            self.attempt(|writer| {
                writer.put(b" ");
                let from = writer.out.len();
                writer.node(bounds, area)?;
                if writer.is_multiline(from) {
                    Err(TooWide)
                } else {
                    Ok(())
                }
            })
        });
        if is_beside {
            return Ok(());
        }
        self.new_line(indent + STEP);
        self.node(bounds, Area::line(indent).before(1)?)
    }
}
