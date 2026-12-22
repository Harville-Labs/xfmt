use super::{
    area::{Area, MAX_WIDTH, STEP, TooWide, Written},
    list::{List, Tactic, Trailing},
    token::Kind,
    tree::{Id, Shape},
    writer::Writer,
};

/// The parts of a function after its name.
#[derive(Clone, Copy, Default)]
struct Parts {
    generics: Option<Id>,
    parameters: Option<Id>,
    output: Option<Id>,
    clause: Option<Id>,
    body: Option<Id>,
}

/// How a `where` clause joins what comes before it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Clause {
    /// On the line of a closing bracket.
    Beside,
    Below,
    /// On one line with the item, which has nothing in its body, if it fits.
    Whole,
}

impl Writer<'_> {
    fn parts(&self, id: Id) -> Parts {
        let mut parts = Parts::default();
        for &kid in self.kids(id) {
            let slot = match self.tree_node(kid).shape {
                Shape::Generics if parts.parameters.is_none() => &mut parts.generics,
                Shape::Parameters => &mut parts.parameters,
                Shape::Where => &mut parts.clause,
                Shape::Block if parts.parameters.is_some() => &mut parts.body,
                _ => &mut parts.output,
            };
            *slot = Some(kid);
        }
        parts
    }

    pub(super) fn function(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let parts = self.parts(id);
        let parameters = parts.parameters.ok_or(TooWide)?;
        let start = self.out.len();
        let has_body = parts.body.is_some();
        let name = parts.generics.unwrap_or(parameters);
        self.qualifiers(node.head, self.tree_node(name).first);
        let name_start = self.out.len() - self.text(self.tree_node(name).first - 1).len();
        if let Some(generics) = parts.generics {
            let used = self.columns(&self.out[start..name_start]) + indent;
            let overhead = if has_body { 4 } else { 2 };
            let area = Area {
                width: MAX_WIDTH.saturating_sub(used + overhead),
                indent,
                align: 0,
                offset: used,
            };
            self.generics_after(generics, name_start, area)?;
        }
        let is_split = self.is_multiline(start);
        let (output_width, breaks_output) = self.output_width(parts.output, indent)?;
        let is_empty = self.kids(parameters).is_empty();
        let used = if is_split {
            self.last_width(start)
        } else {
            self.out.len() - start + indent
        };
        let overhead = if output_width == 0 { 2 } else { 3 };
        let has_clause = parts
            .clause
            .is_some_and(|clause| !self.kids(clause).is_empty());
        let ending = match (has_body, has_clause) {
            (true, true) => 0,
            (true, false) => 2,
            (false, _) => 1,
        };
        let room = MAX_WIDTH.saturating_sub(used + output_width + overhead + ending);
        let row = if is_split || breaks_output { 0 } else { room };
        let in_block = self.parameters(parameters, indent, row)?;
        if is_empty && parts.output.is_none() && self.last_width(start) > MAX_WIDTH {
            return Err(TooWide);
        }
        if let Some(output) = parts.output {
            let width = self.last_width(start) + indent + output_width + 1;
            let limit = match (is_empty, has_clause) {
                (true, _) => MAX_WIDTH + 1,
                (false, true) => MAX_WIDTH,
                (false, false) => MAX_WIDTH - 2,
            };
            let moves = if in_block || is_empty && breaks_output {
                false
            } else {
                self.is_multiline(start) || breaks_output || width > limit
            };
            self.output(output, start, indent, moves)?;
        }
        if let Some(clause) = parts.clause.filter(|&clause| !self.kids(clause).is_empty()) {
            let place = if in_block && parts.output.is_none() {
                Clause::Beside
            } else {
                Clause::Below
            };
            self.where_clause(clause, start, indent, place, has_body)?;
            if has_body {
                self.new_line(indent);
            }
        } else if has_body {
            if self.last_width(start) + indent + 2 > MAX_WIDTH {
                self.new_line(indent)
            } else {
                self.put(b" ")
            }
        }
        let Some(body) = parts.body else {
            self.put(b";");
            return Ok(());
        };
        if !self.comments_before(self.tree_node(body).first).is_empty() {
            return Err(TooWide);
        }
        let open = self.tree_node(body).op;
        let is_bare = self.kids(body).is_empty() && !self.has_comments(open, open + 1);
        if is_bare && (self.is_multiline(start) || self.last_width(start) + indent + 2 > MAX_WIDTH)
        {
            self.put(b"{");
            self.new_line(indent);
            self.put(b"}");
            return Ok(());
        }
        self.block_in_lines(body, Area::line(indent))
    }

    /// Returns the width of `-> Type`, or 0 and `true` when the type spans lines.
    fn output_width(&mut self, output: Option<Id>, indent: usize) -> Written<(usize, bool)> {
        let Some(output) = output else {
            return Ok((0, false));
        };
        let node = self.tree_node(output);
        let area = Area::line(indent).after(3)?;
        if self.fits(node, area) {
            return Ok((self.node_width(node) + 3, false));
        }
        let start = self.point();
        self.node(output, area)?;
        let is_multiline = self.is_multiline(start.at);
        let width = self.columns(&self.out[start.at..]) + 3;
        self.back(start);
        Ok(if is_multiline {
            (0, true)
        } else {
            (width, false)
        })
    }

    /// Whether the last parameter is `...`, which no comma may follow.
    pub(super) fn is_variadic(&self, parameters: &[Id]) -> bool {
        let last = parameters.last().map(|&last| self.tree_node(last).end - 1);
        last.is_some_and(|last| self.token(last).kind == Kind::DotDotDot)
    }

    /// Writes the parameters. Returns whether they are on lines of their own.
    fn parameters(&mut self, id: Id, indent: usize, row: usize) -> Written<bool> {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let close = node.end - 1;
        self.put(b"(");
        if kids.is_empty() {
            if self.has_comments(node.op, close) {
                return Err(TooWide);
            }
            self.put(b")");
            return Ok(false);
        }
        let nested = Area::line(indent + STEP).before(1)?;
        let list = List {
            items: kids,
            open: node.op,
            close,
            area: nested,
            tactic: Tactic::Row,
            trailing: Trailing::Never,
            keeps_blanks: true,
            aligns_comments: true,
            ends_line: true,
        };
        let is_row = row > 0
            && !self.has_line_comments(node.op, close)
            && self.row_width(list, row).is_some();
        if is_row {
            self.list(list)?;
            self.put(b")");
            return Ok(false);
        }
        let trailing = if self.is_variadic(kids) {
            Trailing::Never
        } else {
            Trailing::InColumn
        };
        self.new_line(indent + STEP);
        self.list(List {
            tactic: Tactic::Column,
            trailing,
            ..list
        })?;
        self.new_line(indent);
        self.put(b")");
        Ok(true)
    }

    fn output(&mut self, output: Id, start: usize, indent: usize, moves: bool) -> Written {
        let arrow = self.tree_node(output).first - 1;
        if !self.comments_before(arrow).is_empty() || !self.comments_before(arrow + 1).is_empty() {
            return Err(TooWide);
        }
        let area = if moves {
            self.new_line(indent);
            Area::line(indent)
        } else {
            self.put(b" ");
            let used = if self.is_multiline(start) {
                self.last_width(start) - indent
            } else {
                self.last_width(start)
            };
            let line = Area::line(indent);
            let wider = Area {
                width: line.width + 1,
                ..line
            };
            wider.after(used).unwrap_or(line)
        };
        self.put(b"-> ");
        self.node(output, area.after(3)?)
    }

    /// Writes `where` and one predicate on each line.
    pub(super) fn where_clause(
        &mut self,
        id: Id,
        start: usize,
        indent: usize,
        place: Clause,
        has_comma: bool,
    ) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let first = self.tree_node(kids[0]);
        if !self.comments_before(node.first).is_empty()
            || !self.comments_before(first.first).is_empty()
        {
            return Err(TooWide);
        }
        if place == Clause::Whole && kids.len() == 1 {
            let is_row = self.attempt(|writer| {
                writer.put(b" where ");
                let area = Area::line(indent + STEP).before(1)?;
                writer.predicate(kids[0], area)?;
                let width = writer.columns(&writer.out[start..]) + indent + 3;
                let is_fine = !writer.is_multiline(start) && width <= MAX_WIDTH;
                if is_fine { Ok(()) } else { Err(TooWide) }
            });
            if is_row {
                return Ok(());
            }
        }
        if place != Clause::Below {
            self.put(b" ")
        } else {
            self.new_line(indent)
        }
        self.put(b"where");
        let area = Area::line(indent + STEP).before(1)?;
        self.new_line(area.margin());
        let list = List {
            items: kids,
            open: node.first,
            close: self.list_end(id),
            area,
            tactic: Tactic::Column,
            trailing: if has_comma && place != Clause::Whole {
                Trailing::InColumn
            } else {
                Trailing::Never
            },
            keeps_blanks: false,
            aligns_comments: true,
            ends_line: true,
        };
        self.list(list)
    }

    /// The token after a list that no bracket closes.
    fn list_end(&self, id: Id) -> u32 {
        self.tree_node(id).end
    }

    pub(super) fn predicate(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let from = self.out.len();
        if !node.has(super::tree::EXTRA) {
            self.path(id, area)?;
            return Ok(());
        }
        let (&bounds, subject) = kids.split_last().ok_or(TooWide)?;
        let mut at = node.head;
        for &kid in subject {
            let inner = self.tree_node(kid);
            self.flat_between(at, inner.first);
            if at > node.head && self.token(inner.first).has(super::token::SPACE) {
                self.put(b" ");
            }
            self.node(kid, area.after(self.advance(from, area))?)?;
            at = inner.end;
        }
        self.flat_after(at, node.op + 1);
        self.right_side(bounds, from, area)
    }
}
