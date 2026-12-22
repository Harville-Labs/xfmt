use super::{
    area::{Area, TooWide, Written},
    overflow::Bracketed,
    parse::LIST_WIDTH,
    token::{DROPPED, Kind, MULTILINE},
    tree::{EXTRA, Id, NONE, Shape},
    writer::Writer,
};

impl Writer<'_> {
    /// Writes a node in the room it has, on one line if it can.
    pub(super) fn node(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        if self.fits(node, area) && !self.token(node.first).has(DROPPED) {
            self.flat_node(node);
            return Ok(());
        }
        self.spend(1)?;
        if self.is_skipped(node.first, node.head) {
            self.verbatim(node.first, node.end);
            return Ok(());
        }
        let start = self.point();
        if node.first != node.head && !self.attribute_beside(node, area.width) {
            self.attributes(node.first, node.head, area.margin())?;
        }
        self.apart(id, area)?;
        let written = self.commented - start.commented;
        if written != self.comments_within(node.first, node.end) {
            self.back(start);
            self.verbatim(node.first, node.end);
        }
        Ok(())
    }

    /// Writes a node that is not on one line as it is.
    fn apart(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        match node.shape {
            Shape::Literal => self.literal(node.head),
            Shape::Path | Shape::Bound | Shape::Binding | Shape::Parameter => self.path(id, area),
            Shape::Paren => self.parenthesized(id, area),
            Shape::Tuple => self.tuple(id, area),
            Shape::Array => self.array(id, area),
            Shape::Call => self.call(id, area),
            Shape::Method => self.method(id, area),
            Shape::Chain => self.chain(id, area),
            Shape::Index => self.index(id, area),
            Shape::Prefix => self.prefixed(id, area),
            Shape::Binary => self.binary(id, area),
            Shape::Assign => self.assignment(id, area),
            Shape::Cast | Shape::Repeat => self.pair(id, area),
            Shape::Range => self.range(id, area),
            Shape::StructLiteral => self.struct_literal(id, area),
            Shape::FieldInit => self.field_value(id, area),
            Shape::Base => self.prefixed(id, area),
            Shape::Block => self.block(id, area),
            Shape::If | Shape::While | Shape::For | Shape::Loop => self.control(id, area),
            Shape::Match => self.match_(id, area),
            Shape::Closure => self.closure(id, area),
            Shape::Let => self.let_condition(id, area),
            Shape::Macro => self.macro_call(id, area),
            Shape::PatternName | Shape::PatternField => self.prefixed(id, area),
            Shape::PatternTupleStruct => self.tuple_pattern(id, area),
            Shape::PatternStruct => self.struct_pattern(id, area),
            Shape::PatternOr => self.alternatives(id, area),
            Shape::Generics => self.generics(id, area),
            Shape::FunctionArguments => self.function_type(id, area),
            Shape::Bounds => self.bounds(id, area),
            Shape::GenericParameter => self.generic_parameter(id, area),
            Shape::FunctionPointer => self.function_pointer(id, area),
            Shape::WherePredicate => self.predicate(id, area),
            Shape::Slice => self.around(id, area),
            Shape::FieldDefinition => self.field_definition(id, area),
            Shape::Variant | Shape::TupleVariant => self.variant(id, area),
            _ if self.fits(node, area) => {
                self.flat_node(node);
                Ok(())
            }
            _ => Err(TooWide),
        }
    }

    fn literal(&mut self, at: u32) -> Written {
        let token = self.token(at);
        self.token_text(at);
        if token.has(MULTILINE) || token.kind == Kind::Text {
            Ok(())
        } else {
            Err(TooWide)
        }
    }

    /// Writes the tokens around the nodes below as they are, and lays out those nodes.
    pub(super) fn around(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let start = self.out.len();
        let mut at = node.head;
        for &kid in self.kids(id) {
            let inner = self.tree_node(kid);
            self.flat_between(at, inner.first);
            let rest = self.width(inner.end, node.end);
            self.node(kid, area.after(self.advance(start, area))?.before(rest)?)?;
            at = inner.end;
        }
        self.flat_after(at, node.end);
        Ok(())
    }

    /// Writes tokens and the space that follows them.
    pub(super) fn flat_between(&mut self, first: u32, end: u32) {
        if first >= end {
            return;
        }
        self.flat_after(first, end);
        if self.token(end).has(super::token::SPACE) {
            self.put(b" ");
        }
    }

    /// Writes tokens and the space before them, if they need one.
    pub(super) fn flat_after(&mut self, first: u32, end: u32) {
        if first >= end {
            return;
        }
        let token = self.token(first);
        let line = self.last_line(0);
        let is_apart = line.trim_ascii().is_empty() || line.ends_with(b" ");
        if token.has(super::token::SPACE) && !token.has(DROPPED) && !is_apart {
            self.put(b" ");
        }
        self.flat(first, end);
    }

    fn prefixed(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        if node.shape == Shape::PatternName && node.count == 0 {
            self.flat(node.head, node.end);
            return Ok(());
        }
        let &[inner] = self.kids(id) else {
            return Err(TooWide);
        };
        let from = self.out.len();
        self.flat_between(node.head, self.tree_node(inner).first);
        self.node(inner, area.after(self.columns(&self.out[from..]))?)
    }

    fn parenthesized(&mut self, id: Id, area: Area) -> Written {
        let mut inner = self.kids(id)[0];
        while self.tree_node(id).has(EXTRA) {
            let node = self.tree_node(inner);
            let is_nested = node.shape == Shape::Paren
                && node.first == node.head
                && !self.has_comments(node.head - 1, node.head)
                && !self.has_comments(node.end - 1, node.end);
            if !is_nested {
                break;
            }
            inner = self.kids(inner)[0];
        }
        self.put(b"(");
        self.node(inner, area.after(1)?.before(1)?)?;
        self.put(b")");
        Ok(())
    }

    fn tuple(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        if let &[only] = kids {
            self.put(b"(");
            self.node(only, area.after(1)?.aligned().before(2)?)?;
            self.put(b",)");
            return Ok(());
        }
        let list = Bracketed {
            items: kids,
            open: node.op,
            close: node.end - 1,
            from: self.out.len(),
            limit: LIST_WIDTH,
            trailing: self.trailing(id),
            message: None,
            is_code: true,
            brackets: None,
        };
        self.bracketed(list, area)
    }

    fn array(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let list = Bracketed {
            items: self.kids(id),
            open: node.op,
            close: node.end - 1,
            from: self.out.len(),
            limit: LIST_WIDTH,
            trailing: self.trailing(id),
            message: None,
            is_code: true,
            brackets: None,
        };
        self.bracketed(list, area)
    }

    fn call(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let from = self.out.len();
        self.before_arguments(kids[0], &kids[1..], area)?;
        let list = Bracketed {
            items: &kids[1..],
            open: node.op,
            close: node.end - 1,
            from,
            limit: LIST_WIDTH,
            trailing: self.trailing(id),
            message: None,
            is_code: true,
            brackets: None,
        };
        self.bracketed(list, area)
    }

    /// Writes what is called, with room for the brackets when nothing can go between them.
    fn before_arguments(&mut self, id: Id, arguments: &[Id], area: Area) -> Written {
        if arguments.is_empty()
            && let Ok(narrower) = area.before(2)
            && self.attempt(|writer| writer.node(id, narrower))
        {
            return Ok(());
        }
        self.node(id, area)
    }

    fn method(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let mut arguments = self.kids(id);
        let from = self.out.len();
        self.flat(node.head, node.head + 2);
        if node.has(super::tree::SPLIT) {
            self.put(b"::");
            self.before_arguments(arguments[0], &arguments[1..], area)?;
            arguments = &arguments[1..];
        }
        let list = Bracketed {
            items: arguments,
            open: node.op,
            close: node.end - 1,
            from,
            limit: LIST_WIDTH,
            trailing: self.trailing(id),
            message: None,
            is_code: true,
            brackets: None,
        };
        self.bracketed(list, area)
    }

    fn index(&mut self, id: Id, area: Area) -> Written {
        let &[target, index] = self.kids(id) else {
            return Err(TooWide);
        };
        let from = self.out.len();
        self.node(target, area)?;
        let offset = self.last_width(from) + 1;
        let reserved = area.reserved();
        let beside = if self.is_multiline(from) {
            Area {
                width: super::area::MAX_WIDTH,
                offset: 0,
                ..area
            }
            .after(offset)
            .and_then(|area| area.before(1 + reserved))
        } else {
            area.after(offset).and_then(|area| area.before(1))
        };
        let start = self.point();
        self.put(b"[");
        let content = self.out.len();
        let is_written = beside.is_ok_and(|area| self.node(index, area).is_ok());
        if is_written && !self.is_multiline(content) {
            self.put(b"]");
            return Ok(());
        }
        let overflowed = self.cut(start);
        let nested = area
            .nested()
            .after(1)
            .and_then(|area| area.before(1 + reserved));
        let fits = self.attempt(|writer| {
            writer.new_line(area.deeper().margin());
            writer.put(b"[");
            let content = writer.out.len();
            writer.node(index, nested?)?;
            if is_written && writer.is_multiline(content) {
                Err(TooWide)
            } else {
                Ok(())
            }
        });
        if !fits {
            if !is_written {
                return Err(TooWide);
            }
            self.paste(&overflowed);
        }
        self.put(b"]");
        Ok(())
    }

    fn range(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        if kids.len() == 2 {
            return self.pair(id, area);
        }
        if node.has(EXTRA) {
            let width = self.width(node.op, node.end);
            self.node(kids[0], area.before(width)?)?;
            self.flat_after(node.op, node.end);
            return Ok(());
        }
        self.prefixed(id, area)
    }

    fn let_condition(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let &[pattern, value] = self.kids(id) else {
            return Err(TooWide);
        };
        let from = self.out.len();
        self.put(b"let ");
        self.node(pattern, area.after(4)?.before(2)?)?;
        self.flat_after(node.op, node.op + 1);
        self.right_side(value, from, area)
    }

    fn field_value(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        if node.op == NONE {
            self.flat(node.head, node.end);
            return Ok(());
        }
        let start = self.out.len();
        self.flat(node.head, node.op + 1);
        let used = self.columns(&self.out[start..]) + 1;
        let value = self.kids(id)[0];
        let is_beside = self.attempt(|writer| {
            writer.put(b" ");
            writer.node(value, area.after(used)?)
        });
        if is_beside {
            return Ok(());
        }
        let nested = Area::line(area.deeper().margin());
        self.new_line(nested.margin());
        self.node(value, nested)
    }
}
