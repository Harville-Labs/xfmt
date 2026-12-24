use std::ops::Range;

use xfmt_syntax::Node;

use super::super::{
    head::{EachHead, find_word},
    layout::{Layout, Space},
    text::{newlines_after, newlines_before, trimmed, without_start},
};
use crate::typescript::{Form, Group};

impl Layout<'_> {
    /// Writes `{a}`, `{@html a}` or `{const a = b}`.
    pub(super) fn tag(&mut self, node: &Node) {
        let name = self.slice(&node.name);
        let inner = without_start(self.source, node.inner.clone());
        self.word("{");
        if !name.is_empty() {
            self.word("@");
            self.copy(node.name.clone());
            if !inner.is_empty() {
                self.word(" ");
            }
        }
        match name {
            b"const" => {
                self.code(inner, Form::Declarator, b'"');
            }
            b"" if is_declaration(self.slice(&inner)) => {
                self.code(inner, Form::Declaration, b'"');
            }
            b"debug" => {
                self.flat_code(inner, Form::Expressions);
            }
            _ => {
                self.code(inner, Form::Expression, b'"');
            }
        }
        self.word("}");
    }

    pub(super) fn block(&mut self, id: u32) {
        let name = self.name_of(id);
        self.doc.open(Group::Fits);
        for branch in self.markup.children(id).collect::<Vec<_>>() {
            self.branch(branch);
        }
        self.word("{/");
        self.copy(self.node(id).name.clone());
        self.word("}");
        if matches!(name, b"if" | b"each" | b"key") {
            self.doc.break_parent();
        }
        self.doc.close();
    }

    fn branch(&mut self, id: u32) {
        let node = self.node(id).clone();
        let is_first = node.previous == xfmt_syntax::NO_NODE;
        self.word(if is_first { "{#" } else { "{:" });
        match self.slice(&node.name) {
            name if name.starts_with(b"else") && name.ends_with(b"if") => self.word("else if"),
            _ => self.copy(node.name.clone()),
        }
        let inner = without_start(self.source, node.inner.clone());
        if !inner.is_empty() {
            self.word(" ");
            self.head(self.slice(&node.name), inner);
        }
        self.word("}");
        self.branch_children(id);
    }

    fn head(&mut self, name: &[u8], inner: Range<usize>) {
        match name {
            b"snippet" => {
                self.code(inner, Form::Snippet, b'"');
            }
            b"each" => self.each_head(inner),
            b"await" => {
                let binding = [&b"then"[..], b"catch"]
                    .into_iter()
                    .find_map(|word| find_word(self.source, inner.clone(), word));
                let Some(word) = binding else {
                    self.flat_code(inner, Form::Expression);
                    return;
                };
                self.flat_code(inner.start..word.start, Form::Expression);
                self.word(" ");
                self.copy(word.clone());
                if !trimmed(self.source, word.end..inner.end).is_empty() {
                    self.word(" ");
                    self.flat_code(word.end..inner.end, Form::Pattern);
                }
            }
            b"then" | b"catch" => {
                self.flat_code(inner, Form::Pattern);
            }
            _ => {
                self.flat_code(inner, Form::Expression);
            }
        }
    }

    /// Writes `a as b, index (key)`.
    fn each_head(&mut self, inner: Range<usize>) {
        let head = EachHead::read(self.source, inner);
        self.flat_code(head.list, Form::Expression);
        if let Some(item) = head.item {
            self.word(" as ");
            self.flat_code(item, Form::Pattern);
        }
        if let Some(index) = head.index {
            self.word(", ");
            self.copy(index);
        }
        if let Some(key) = head.key {
            self.word(" (");
            self.flat_code(key, Form::Expression);
            self.word(")");
        }
    }

    fn branch_children(&mut self, id: u32) {
        if self.space == Space::Exact {
            return self.children(id);
        }
        let Some(first) = self.markup.children(id).next() else {
            return;
        };
        let last = self.node(id).last;
        let has_space = (self.starts_with_space(first), self.ends_with_space(last));
        let is_broken = has_space.0 && newlines_before(self.text_of(first)) > 0
            || has_space.1 && newlines_after(self.text_of(last)) > 0;
        let is_blank = first == last && self.is_blank_text(first);
        self.trim_start(first);
        self.trim_end(last);
        if is_blank {
            return if is_broken {
                self.doc.hard_line(false);
            } else {
                self.line();
            };
        }
        let edge = |layout: &mut Self, has_space: bool| {
            if has_space && is_broken {
                layout.doc.hard_line(false);
            } else if has_space {
                layout.line();
            }
        };
        self.indented(|layout| {
            edge(layout, has_space.0);
            layout.group(Group::Fits, |layout| layout.children(id));
        });
        edge(self, has_space.1);
    }
}

fn is_declaration(code: &[u8]) -> bool {
    [&b"const"[..], b"let"].into_iter().any(|word| {
        code.strip_prefix(word)
            .is_some_and(|rest| rest.first().is_some_and(u8::is_ascii_whitespace))
    })
}
