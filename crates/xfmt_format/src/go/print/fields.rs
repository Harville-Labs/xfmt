use super::{Blank, Printer};
use crate::go::tree::{At, Id, List, Node};

/// The longest field of a struct or interface on one line.
const SHORT: u32 = 30;

impl Printer<'_> {
    pub(super) fn structure(&mut self, open: At, fields: List, close: At) {
        let items = self.items(fields);
        if self.is_short(open, items, close) {
            self.short_struct(open, items, close);
            return;
        }
        self.open_fields(open, items, close);
        let blank = if items.len() == 1 {
            Blank::Space
        } else {
            Blank::Column
        };
        let slot = self.open_slot();
        for (index, &field) in items.iter().enumerate() {
            if self.is_over() {
                break;
            }
            if index > 0 {
                let is_section = self.is_multiline(slot);
                self.break_line(self.first_line(field), 1, None, is_section);
            }
            self.state.start = Some(slot);
            self.field(field, blank);
        }
        self.close_slot();
        self.close_fields(close);
    }

    fn field(&mut self, id: Id, blank: Blank) {
        let Node::Field {
            names,
            of,
            tag,
            is_remarked,
        } = self.tree.node(id)
        else {
            return;
        };
        let mut columns = 2;
        if !names.is_empty() {
            self.loose_list(names, 1, false);
            self.blank(blank);
            columns = 1;
        }
        self.expression(of);
        if let Some(tag) = tag {
            if !names.is_empty() && blank == Blank::Column {
                self.blank(blank);
            }
            self.blank(blank);
            self.placed(tag);
            columns = 0;
        }
        if is_remarked {
            self.remark(columns, blank);
        }
    }

    pub(super) fn interface(&mut self, open: At, fields: List, close: At) {
        let items = self.items(fields);
        if self.is_short(open, items, close) {
            self.placed(open);
            if let &[element] = items {
                self.space();
                self.element(element);
                self.space();
            }
            self.placed(close);
            return;
        }
        self.open_fields(open, items, close);
        let slot = self.open_slot();
        for (index, &element) in items.iter().enumerate() {
            if self.is_over() {
                break;
            }
            if index > 0 {
                let is_section = self.is_multiline(slot);
                self.break_line(self.first_line(element), 1, None, is_section);
            }
            self.state.start = Some(slot);
            self.element(element);
        }
        self.close_slot();
        self.close_fields(close);
    }

    fn element(&mut self, id: Id) {
        let Node::Field { names, of, .. } = self.tree.node(id) else {
            return;
        };
        if let &[name] = self.items(names) {
            self.expression(name);
            self.signature(of);
        } else {
            self.expression(of);
        }
    }

    /// Whether the braces and at most one short field between them stay on one line.
    fn is_short(&mut self, open: At, items: &[Id], close: At) -> bool {
        let is_one_line = self.line_of(open) == self.line_of(close);
        if !is_one_line || self.has_comment_before(self.position(close)) {
            return false;
        }
        let &[field] = items else {
            return items.is_empty();
        };
        let Node::Field {
            names,
            of,
            tag: None,
            is_remarked: false,
        } = self.tree.node(field)
        else {
            return false;
        };
        self.size(of, SHORT) + u32::from(!names.is_empty()) <= SHORT
    }

    fn short_struct(&mut self, open: At, items: &[Id], close: At) {
        self.placed(open);
        if let &[field] = items
            && let Node::Field { names, of, .. } = self.tree.node(field)
        {
            self.space();
            for (index, &name) in self.items(names).iter().enumerate() {
                if index > 0 {
                    self.comma();
                    self.space();
                }
                self.expression(name);
            }
            if !names.is_empty() {
                self.space();
            }
            self.expression(of);
            self.space();
        }
        self.placed(close);
    }

    fn open_fields(&mut self, open: At, items: &[Id], close: At) {
        let has_comment = self.has_comment_before(self.position(close));
        self.space();
        self.placed(open);
        self.blank(Blank::Indent);
        if has_comment || !items.is_empty() {
            self.blank(Blank::Section);
        }
    }

    fn close_fields(&mut self, close: At) {
        self.blank(Blank::Unindent);
        self.blank(Blank::Section);
        self.placed(close);
    }
}
