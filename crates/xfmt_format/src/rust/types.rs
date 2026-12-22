use super::{
    area::{Area, MAX_WIDTH, TooWide, Written},
    list::{List, Tactic, Trailing},
    overflow::Bracketed,
    token::Kind,
    tree::{EXTRA, Id, Shape},
    writer::Writer,
};

impl Writer<'_> {
    /// Writes the tokens around the nodes below, and lays out those nodes where they start.
    pub(super) fn path(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let start = self.out.len();
        let mut at = node.head;
        for &kid in self.kids(id) {
            let inner = self.tree_node(kid);
            self.flat_between(at, inner.first);
            self.node(kid, area.after(self.advance(start, area))?)?;
            at = inner.end;
        }
        self.flat_after(at, node.end);
        let is_checked = matches!(node.shape, Shape::Path | Shape::Bound);
        if is_checked && self.first_width(start) > area.width {
            Err(TooWide)
        } else {
            Ok(())
        }
    }

    /// Writes tokens that start an item or a type, with the ABI that `extern` alone means.
    pub(super) fn qualifiers(&mut self, first: u32, end: u32) {
        for at in first..end {
            if at > first {
                self.flat_after(at, at + 1);
            } else {
                self.flat(at, at + 1);
            }
            let next = self.token(at + 1).kind;
            if self.token(at).kind == Kind::Extern && !matches!(next, Kind::Text | Kind::Crate) {
                self.put(b" \"C\"");
            }
        }
    }

    pub(super) fn function_pointer(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let start = self.out.len();
        let mut at = node.head;
        for &kid in kids {
            let inner = self.tree_node(kid);
            self.qualifiers(at, inner.first);
            self.node(kid, area.after(self.advance(start, area))?)?;
            at = inner.end;
        }
        Ok(())
    }

    pub(super) fn generics(&mut self, id: Id, area: Area) -> Written {
        let from = self.out.len();
        self.generics_after(id, from, area)
    }

    /// Writes generic arguments after a name that starts at `from`.
    pub(super) fn generics_after(&mut self, id: Id, from: usize, area: Area) -> Written {
        let node = self.tree_node(id);
        let list = Bracketed {
            items: self.kids(id),
            open: node.op,
            close: node.end - 1,
            from,
            limit: MAX_WIDTH,
            trailing: Trailing::InColumn,
            message: None,
            is_code: false,
            brackets: None,
        };
        self.bracketed(list, area)
    }

    /// Writes `(A, B) -> C`.
    pub(super) fn function_type(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let (inputs, output) = if node.has(EXTRA) {
            let (&output, inputs) = kids.split_last().ok_or(TooWide)?;
            (inputs, Some(output))
        } else {
            (kids, None)
        };
        let close = output.map_or(node.end, |output| self.tree_node(output).first - 1) - 1;
        let start = self.point();
        let mut output_width = 0;
        let mut breaks_output = false;
        if let Some(output) = output {
            self.put(b" -> ");
            self.node(output, area.after(4)?)?;
            output_width = self.first_width(start.at);
            breaks_output = self.is_multiline(start.at);
        }
        let output_text = self.cut(start);
        let nested = Area::line(area.indent + super::area::STEP);
        let list = List {
            items: inputs,
            open: node.op,
            close,
            area: nested,
            tactic: Tactic::Row,
            trailing: Trailing::Never,
            keeps_blanks: true,
            aligns_comments: true,
            ends_line: true,
        };
        self.put(b"(");
        let limit = area.width.saturating_sub(2 + output_width);
        let is_row = inputs.is_empty()
            || !breaks_output
                && !self.has_line_comments(node.op, close)
                && self.row_width(list, limit).is_some();
        if is_row {
            self.list(list)?;
            self.put(b")");
        } else {
            self.new_line(nested.margin());
            self.list(List {
                tactic: Tactic::Column,
                trailing: if self.is_variadic(inputs) {
                    Trailing::Never
                } else {
                    Trailing::InColumn
                },
                ..list
            })?;
            self.new_line(area.indent);
            self.put(b")");
        }
        if output.is_some() {
            if self.last_width(start.at) + output_width > area.width {
                self.new_line(nested.margin());
                self.put(output_text.text.trim_ascii_start());
            } else {
                self.paste(&output_text);
            }
        }
        Ok(())
    }

    pub(super) fn bounds(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let first = self.tree_node(self.kids(id)[0]).first;
        let keyword = self.token(node.head).kind;
        let mut area = area;
        if first > node.head {
            self.flat(node.head, first);
            self.put(b" ");
            if keyword == Kind::Dyn {
                area = area.after(4)?;
            }
        }
        let is_indented = keyword != Kind::Impl;
        self.joined_bounds(id, area, is_indented)
    }

    fn joined_bounds(&mut self, id: Id, area: Area, is_indented: bool) -> Written {
        let kids = self.kids(id);
        let start = self.point();
        let is_row = self.attempt(|writer| writer.bounds_in_row(kids, start.at, area));
        if is_row {
            return Ok(());
        }
        let has_long_arguments = |&bound: &Id| self.has_several_arguments(bound);
        if kids.len() == 1 && !has_long_arguments(&kids[0]) {
            for &kid in kids {
                self.node(kid, area)?;
            }
            return Ok(());
        }
        let nested = if is_indented { area.nested() } else { area };
        let mut extends = false;
        for (index, &kid) in kids.iter().enumerate() {
            if index > 0 {
                if extends {
                    self.put(b" ");
                } else {
                    self.new_line(nested.margin());
                }
                self.put(b"+ ");
            }
            let from = self.out.len();
            self.node(kid, nested)?;
            extends = self.is_multiline(from) && self.ends_in_closers(from);
        }
        Ok(())
    }

    fn bounds_in_row(&mut self, kids: &[Id], start: usize, area: Area) -> Written {
        for (index, &kid) in kids.iter().enumerate() {
            if index > 0 {
                self.put(b" + ");
            }
            self.node(kid, area)?;
        }
        if self.is_multiline(start) || self.columns(&self.out[start..]) > area.width {
            return Err(TooWide);
        }
        Ok(())
    }

    /// Whether the path of the bound has several parts or several generic arguments.
    fn has_several_arguments(&self, bound: Id) -> bool {
        let node = self.tree_node(bound);
        let Some(&path) = self.kids(bound).last() else {
            return false;
        };
        let inner = self.tree_node(path);
        let has_parts = (inner.first..inner.end).any(|at| self.token(at).kind == Kind::PathSep);
        node.shape == Shape::Bound
            && (has_parts
                || self.kids(path).first().is_some_and(|&arguments| {
                    self.tree_node(arguments).shape == Shape::Generics
                        && self.kids(arguments).len() > 1
                }))
    }

    pub(super) fn generic_parameter(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let start = self.out.len();
        let mut at = node.head;
        for &kid in self.kids(id) {
            let inner = self.tree_node(kid);
            self.flat_between(at, inner.first);
            let room = if inner.shape == Shape::Bounds {
                area
            } else {
                area.after(self.advance(start, area))?
            };
            self.node(kid, room)?;
            at = inner.end;
        }
        self.flat_after(at, node.end);
        Ok(())
    }
}
