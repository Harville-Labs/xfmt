use super::{Blank, Printer};
use crate::go::tree::{Id, Node};

/// What a list of parameters belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Owner {
    Function,
    Type,
}

impl Printer<'_> {
    pub(super) fn signature(&mut self, id: Id) {
        let Node::Signature {
            generics,
            parameters,
            results,
        } = self.tree.node(id)
        else {
            return;
        };
        if let Some(generics) = generics {
            self.parameters(generics, Owner::Function);
        }
        self.parameters(parameters, Owner::Function);
        let Some(results) = results else { return };
        let Node::Parameters { fields, .. } = self.tree.node(results) else {
            return;
        };
        if fields.is_empty() {
            return;
        }
        self.space();
        if let &[field] = self.items(fields)
            && let Node::Field { names, of, .. } = self.tree.node(field)
            && names.is_empty()
        {
            self.expression(self.tree.bare(of));
            return;
        }
        self.parameters(results, Owner::Function);
    }

    pub(super) fn parameters(&mut self, id: Id, owner: Owner) {
        let Node::Parameters { fields, .. } = self.tree.node(id) else {
            return;
        };
        let (open, close) = (self.tree.first(id), self.tree.last(id));
        self.placed(open);
        let mut previous = self.line_of(open);
        let mut is_indented = false;
        for (index, &field) in self.items(fields).iter().enumerate() {
            let Node::Field { names, of, .. } = self.tree.node(field) else {
                continue;
            };
            let line = self.first_line(field);
            let needs_break = previous < line;
            if index > 0 {
                if !needs_break {
                    self.place(self.tree.first(field));
                }
                self.comma();
            }
            let indent = (!is_indented).then_some(Blank::Indent);
            if needs_break && self.break_line(line, 0, indent, true) > 0 {
                is_indented = true;
            } else if index > 0 {
                self.space();
            }
            if !names.is_empty() {
                self.loose_list(names, 1, !is_indented);
                self.space();
            }
            self.expression(self.tree.bare(of));
            previous = self.last_line(field);
        }
        if !fields.is_empty() {
            let line = self.line_of(close);
            if previous < line {
                self.comma();
                self.break_line(line, 0, None, true);
            } else if owner == Owner::Type && self.needs_comma(id) {
                self.comma();
            }
        }
        if is_indented {
            self.blank(Blank::Unindent);
        }
        self.placed(close);
    }

    /// Whether `[P *C]` needs a comma so that it doesn't read as the length of an array.
    fn needs_comma(&self, id: Id) -> bool {
        let Node::Parameters { fields, .. } = self.tree.node(id) else {
            return false;
        };
        let &[field] = self.items(fields) else {
            return false;
        };
        match self.tree.node(field) {
            Node::Field { names, of, .. } => {
                names.len() == 1 && self.joins_name(self.tree.bare(of))
            }
            _ => false,
        }
    }

    /// Whether a name and this constraint read as one value, as in `P *C`.
    fn joins_name(&self, mut id: Id) -> bool {
        let is_element = |id| self.tree.is_type_element(id, &self.lexed.tokens);
        loop {
            match self.tree.node(id) {
                Node::Star(inner) | Node::Parentheses(inner) => return !is_element(inner),
                Node::Binary { left, right, .. } => {
                    if is_element(right) {
                        return false;
                    }
                    id = left;
                }
                _ => return false,
            }
        }
    }
}
