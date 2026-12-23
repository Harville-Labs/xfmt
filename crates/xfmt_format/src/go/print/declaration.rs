use std::num::NonZeroU32;

use super::{Blank, Printer, signature::Owner};
use crate::go::{
    token::Kind,
    tree::{At, Id, List, Move, Node},
};

impl Printer<'_> {
    pub(super) fn file(&mut self) {
        self.placed(At::new(1));
        self.space();
        self.placed(At::new(2));
        let mut previous = Kind::None;
        for &declaration in self.items(self.tree.declarations) {
            let first = self.tree.first(declaration);
            let keyword = self.kind_of(first);
            let is_documented = self.lexed.tokens[first.index()].is_documented;
            let least = if keyword != previous || is_documented {
                2
            } else {
                1
            };
            let is_section =
                keyword == Kind::Func && self.last_line(declaration) > self.first_line(declaration);
            self.break_line(self.line_of(first), least, None, is_section);
            match self.tree.node(declaration) {
                Node::Group { .. } => self.group(declaration),
                _ => self.method(declaration),
            }
            previous = keyword;
        }
        self.blank(Blank::Line);
    }

    /// Writes an `import`, `const`, `var` or `type`.
    pub(super) fn group(&mut self, id: Id) {
        let Node::Group { open, specs } = self.tree.node(id) else {
            return;
        };
        let first = self.tree.first(id);
        self.placed(first);
        self.space();
        let items = self.items(specs);
        let Some(open) = open else {
            if let &[spec] = items {
                self.spec(spec, true, true);
            }
            return;
        };
        self.placed(open);
        if !items.is_empty() {
            self.blank(Blank::Indent);
            self.blank(Blank::Section);
            let is_values = matches!(self.kind_of(first), Kind::Const | Kind::Var);
            let kept = if items.len() > 1 && is_values {
                self.kept_type_columns(items)
            } else {
                Vec::new()
            };
            let slot = self.open_slot();
            for (index, &spec) in items.iter().enumerate() {
                if self.is_over() {
                    break;
                }
                if index > 0 {
                    let is_section = self.is_multiline(slot);
                    self.break_line(self.spec_line(spec), 1, None, is_section);
                }
                self.state.start = Some(slot);
                match kept.get(index) {
                    Some(&keeps_type) => self.value_columns(spec, keeps_type),
                    None => self.spec(spec, items.len() == 1, false),
                }
            }
            self.close_slot();
            self.blank(Blank::Unindent);
            self.blank(Blank::Section);
        }
        self.placed(self.tree.last(id));
    }

    /// The line that a declaration in a group starts on, after sorting.
    fn spec_line(&self, spec: Id) -> u32 {
        match self.tree.node(spec) {
            Node::Import {
                moved: Some(moved), ..
            } => self.lexed.line_of(self.tree.moved(moved).start),
            _ => self.first_line(spec),
        }
    }

    /// Decides which rows keep an empty column for a type. A run of rows with values needs one
    /// if any of them has a type.
    fn kept_type_columns(&self, items: &[Id]) -> Vec<bool> {
        let mut kept = vec![false; items.len()];
        let mut start = None;
        let mut has_type = false;
        for (index, &item) in items.iter().enumerate() {
            let Node::Values { of, values, .. } = self.tree.node(item) else {
                continue;
            };
            if values.is_empty() {
                if let Some(start) = start.take() {
                    kept[start..index].fill(has_type);
                }
            } else if start.is_none() {
                start = Some(index);
                has_type = false;
            }
            has_type |= of.is_some();
        }
        if let Some(start) = start {
            kept[start..].fill(has_type);
        }
        kept
    }

    fn value_columns(&mut self, id: Id, keeps_type: bool) {
        let Node::Values {
            names,
            of,
            values,
            is_remarked,
        } = self.tree.node(id)
        else {
            return;
        };
        self.loose_list(names, 1, false);
        let mut columns = 3;
        if of.is_some() || keeps_type {
            self.blank(Blank::Column);
            columns -= 1;
        }
        if let Some(of) = of {
            self.expression(of);
        }
        if !values.is_empty() {
            self.blank(Blank::Column);
            self.symbol(Kind::Assign, "=");
            self.space();
            self.loose_list(values, 1, true);
            columns -= 1;
        }
        if is_remarked {
            self.remark(columns, Blank::Column);
        }
    }

    fn spec(&mut self, id: Id, is_alone: bool, indents: bool) {
        match self.tree.node(id) {
            Node::Import {
                name, path, moved, ..
            } => self.import(name, path, moved),
            Node::Values {
                names,
                of,
                values,
                is_remarked,
            } => {
                self.values(names, of, values, indents);
                if is_remarked {
                    self.remark(0, Blank::Space);
                }
            }
            Node::Type {
                generics,
                assign,
                of,
                is_remarked,
            } => {
                self.placed(self.tree.first(id));
                if let Some(generics) = generics {
                    self.parameters(generics, Owner::Type);
                }
                self.blank(if is_alone {
                    Blank::Space
                } else {
                    Blank::Column
                });
                if assign.is_some() {
                    self.symbol(Kind::Assign, "=");
                    self.space();
                }
                self.expression(of);
                if is_remarked {
                    self.remark(0, Blank::Space);
                }
            }
            _ => {}
        }
    }

    fn values(&mut self, names: List, of: Option<Id>, values: List, indents: bool) {
        self.loose_list(names, 1, indents);
        if let Some(of) = of {
            self.space();
            self.expression(of);
        }
        if !values.is_empty() {
            self.space();
            self.symbol(Kind::Assign, "=");
            self.space();
            self.loose_list(values, 1, true);
        }
    }

    fn import(&mut self, name: Option<At>, path: At, moved: Option<NonZeroU32>) {
        let moved: Option<Move> = moved.map(|moved| self.tree.moved(moved));
        let start = moved.map(|moved| self.position_of(moved.start));
        if let Some(name) = name {
            self.state.position = start.unwrap_or_else(|| self.position(name));
            self.token(name);
            self.space();
        }
        self.state.position = start.unwrap_or_else(|| self.position(path));
        let text = self.text_of(path);
        match quoted_path(text) {
            Some(quoted) => self.symbol(Kind::Text, &quoted),
            None => self.symbol(Kind::Text, text),
        }
        if let Some(moved) = moved {
            self.state.position = self.position_of(moved.end);
        }
    }

    fn method(&mut self, id: Id) {
        let Node::Method {
            receiver,
            name,
            signature,
            body,
        } = self.tree.node(id)
        else {
            return;
        };
        let first = self.tree.first(id);
        self.placed(first);
        self.space();
        let start = self.state.column - "func ".len() as u32;
        if let Some(receiver) = receiver {
            self.parameters(receiver, Owner::Function);
            self.space();
        }
        self.placed(name);
        self.signature(signature);
        if let Some(body) = body {
            let size = self.distance(first, start);
            self.function_body(size, Blank::Column, body);
        }
    }
}

/// Turns `` `path` `` into `"path"`, or returns `None` if there is nothing to change.
fn quoted_path(text: &str) -> Option<String> {
    let path = text.strip_prefix('`')?.strip_suffix('`')?;
    let is_plain = |letter: char| {
        letter.is_alphanumeric()
            || letter.is_ascii_graphic() && !"!\"#$%&'()*,:;<=>?[\\]^{|}`".contains(letter)
    };
    (!path.is_empty() && path.chars().all(is_plain)).then(|| format!("\"{path}\""))
}
