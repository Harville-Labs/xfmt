//! Struct literals and patterns.

use super::{
    area::{Area, TooWide, Written},
    list::{List, Tactic, Trailing},
    overflow::Bracketed,
    parse::FIELDS_WIDTH,
    token::Kind,
    tree::{EXTRA, IN_MACRO, Id, Shape, TRAILING},
    writer::Writer,
};

/// The widest pattern that shares its line with others when a list of them is split.
const SHORT_PATTERN: usize = 20;

impl Writer<'_> {
    pub(super) fn struct_literal(&mut self, id: Id, area: Area) -> Written {
        let kids = self.kids(id);
        let has_base = kids
            .last()
            .is_some_and(|&last| self.tree_node(last).shape == Shape::Base);
        self.braced_fields(id, has_base, area)
    }

    pub(super) fn struct_pattern(&mut self, id: Id, area: Area) -> Written {
        let kids = self.kids(id);
        let has_rest = kids.len() > 1 && self.is_rest(kids[kids.len() - 1]);
        self.braced_fields(id, has_rest, area)
    }

    /// Whether the node is `..`.
    pub(super) fn is_rest(&self, id: Id) -> bool {
        let node = self.tree_node(id);
        node.shape == Shape::Leaf && self.token(node.head).kind == Kind::DotDot
    }

    /// Writes `Path { a, b: c }`. No comma can follow `..`, which `is_open` says there is.
    fn braced_fields(&mut self, id: Id, is_open: bool, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let start = self.out.len();
        self.node(kids[0], area.before(2)?)?;
        self.put(b" {");
        let used = self.advance(start, area);
        let is_split = self.is_multiline(start);
        let fields = &kids[1..];
        let close = node.end - 1;
        if fields.is_empty() {
            if self.has_comments(node.op, close) {
                return Err(TooWide);
            }
            self.put(b"}");
            return Ok(());
        }
        let nested = area.nested();
        let list = List {
            items: fields,
            open: node.op,
            close,
            area: nested.before(1)?,
            tactic: Tactic::Row,
            trailing: Trailing::Never,
            keeps_blanks: true,
            aligns_comments: true,
            ends_line: true,
        };
        let limit = FIELDS_WIDTH.min(area.width.saturating_sub(used + 3));
        let is_row = !is_split
            && !self.has_line_comments(node.op, close)
            && self.row_width(list, limit).is_some();
        if is_row {
            self.put(b" ");
            self.list(list)?;
            self.put(b" }");
            return Ok(());
        }
        let is_rest = is_open && self.is_rest(fields[fields.len() - 1]);
        let others = List {
            items: &fields[..fields.len() - 1],
            ..list
        };
        if is_rest
            && !self.has_line_comments(node.op, close)
            && self.row_width(others, limit).is_some()
        {
            self.new_line(nested.margin());
            self.list(list)?;
            self.new_line(area.margin());
            self.put(b"}");
            return Ok(());
        }
        let is_kept = node.has(IN_MACRO) && !node.has(TRAILING);
        let trailing = if is_open || is_kept {
            Trailing::Never
        } else {
            Trailing::InColumn
        };
        self.new_line(nested.margin());
        self.list(List {
            tactic: Tactic::Column,
            trailing,
            ..list
        })?;
        self.new_line(area.margin());
        self.put(b"}");
        Ok(())
    }

    pub(super) fn has_line_comments(&self, open: u32, close: u32) -> bool {
        let from = self.token(open).comments as usize;
        let to = self.token(close).comments as usize;
        self.comments[from..to]
            .iter()
            .any(|comment| !comment.is_block)
    }

    pub(super) fn tuple_pattern(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let mut items = self.kids(id);
        let from = self.out.len();
        let mut has_path = false;
        if node.has(EXTRA) {
            self.node(items[0], area)?;
            items = &items[1..];
            has_path = true;
        }
        let ends_in_rest = items.last().is_some_and(|&last| self.is_rest(last));
        let trailing = if ends_in_rest {
            Trailing::Never
        } else if !has_path && items.len() == 1 {
            Trailing::Always
        } else {
            Trailing::InColumn
        };
        let list = Bracketed {
            items,
            open: node.op,
            close: node.end - 1,
            from,
            limit: super::area::MAX_WIDTH,
            trailing,
            message: None,
            is_code: false,
            brackets: None,
        };
        self.bracketed(list, area)
    }

    pub(super) fn is_overflowing_pattern(&self, id: Id) -> bool {
        matches!(
            self.tree_node(id).shape,
            Shape::PatternTupleStruct | Shape::PatternStruct
        )
    }

    /// Writes `a | b | c`, each on its own line if they do not all fit on one.
    pub(super) fn alternatives(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        if kids.iter().skip(1).any(|&kid| {
            let first = self.tree_node(kid).first;
            self.token(first).comments != self.token(first - 2).comments
        }) {
            return Err(TooWide);
        }
        let start = self.point();
        if self.node_width(node) <= area.width + 8 {
            let is_row = self.attempt(|writer| {
                for (index, &kid) in kids.iter().enumerate() {
                    if index > 0 {
                        writer.put(b" | ");
                    }
                    writer.node(kid, area)?;
                }
                let is_wide = writer.columns(&writer.out[start.at..]) > area.width;
                if is_wide || writer.is_multiline(start.at) {
                    Err(TooWide)
                } else {
                    Ok(())
                }
            });
            if is_row {
                return Ok(());
            }
        }
        let is_short = |&kid: &Id| {
            self.node_width(self.tree_node(kid)) <= SHORT_PATTERN && self.is_short_pattern(kid)
        };
        let fills = kids.iter().all(is_short);
        let mut row = self.out.len();
        for (index, &kid) in kids.iter().enumerate() {
            if index > 0 {
                let width = self.node_width(self.tree_node(kid)) + 2;
                if fills && self.columns(&self.out[row..]) + 1 + width <= area.width {
                    self.put(b" | ");
                } else {
                    self.new_line(area.margin());
                    row = self.out.len();
                    self.put(b"| ");
                }
            }
            self.node(kid, area)?;
        }
        Ok(())
    }

    fn is_short_pattern(&self, id: Id) -> bool {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        match node.shape {
            Shape::Leaf | Shape::Literal => true,
            Shape::Prefix | Shape::Paren => self.is_short_pattern(kids[0]),
            Shape::PatternOr => kids.iter().all(|&kid| self.is_short_pattern(kid)),
            Shape::PatternTupleStruct if node.has(EXTRA) => {
                let path = self.tree_node(kids[0]);
                path.end - path.first == 1 && kids.len() <= 2
            }
            Shape::PatternTupleStruct => kids.len() <= 1,
            Shape::PatternName => kids.is_empty(),
            _ => false,
        }
    }
}
