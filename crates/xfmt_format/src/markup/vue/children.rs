use xfmt_syntax::NodeKind;

use super::{
    super::{
        layout::Layout,
        text::{is_blank, words},
    },
    Page,
    facts::breaks_between,
};
use crate::typescript::{FLAT, Form, Group, HUG, Id, When};

/// What is between two nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Between {
    Nothing,
    /// A space that the compiler drops once a line breaks there.
    Space,
    Soft,
    Line,
    Hard,
}

impl Page<'_, '_> {
    fn between(&self, previous: u32, next: u32) -> Between {
        let fact = self.fact(next);
        let prefers_hard = self.prefers_hard_line_before(next);
        if self.is_text_like(previous) && self.is_text_like(next) {
            return match (fact.shows_before, fact.has_space_before) {
                (true, false) => Between::Nothing,
                _ if prefers_hard => Between::Hard,
                (true, true) => Between::Line,
                (false, _) => Between::Soft,
            };
        }
        let takes_end = self.takes_end_of_previous(next);
        let is_element = |id| self.is(id, NodeKind::Element);
        if is_element(previous) && is_element(next) && fact.shows_before && fact.has_space_before {
            let has_break = self.starts_line(next);
            return if has_break {
                Between::Hard
            } else {
                Between::Space
            };
        }
        let holds_only_code = matches!(*self.fact(previous).children, [only]
            if self.is(only, NodeKind::Expression));
        if takes_end && holds_only_code && self.fact(previous).has_space_before {
            return Between::Nothing;
        }
        let breaks_inside = self.is_off_marker(previous)
            || self.first(next).is_some()
            || self.is(next, NodeKind::Expression)
            || self.is_self_closing(next)
            || !self.node(next).attributes.is_empty();
        let ends_with_line = self.is_self_closing(previous) && takes_end;
        if self.takes_start_of_next(previous) && breaks_inside || ends_with_line {
            return Between::Nothing;
        }
        if self.is(next, NodeKind::Comment) && fact.shows_before && !fact.has_space_before {
            return Between::Soft;
        }
        let gives_twice = takes_end
            && self.last(previous).is_some_and(|last| {
                self.takes_start_of_closing_tag(last)
                    && (self.is(last, NodeKind::Expression)
                        || self
                            .last(last)
                            .is_some_and(|last| self.takes_start_of_closing_tag(last)))
            });
        if !fact.shows_before || prefers_hard || gives_twice {
            Between::Hard
        } else if fact.has_space_before {
            Between::Line
        } else {
            Between::Soft
        }
    }

    fn prefers_hard_line_before(&self, id: u32) -> bool {
        let stands_apart = |id| {
            self.is(id, NodeKind::Comment)
                || self.is(id, NodeKind::Declaration)
                || self.is(id, NodeKind::Element)
                    && matches!(self.name_of(id), b"script" | b"select")
                || self.starts_line(id) && self.ends_line(id)
        };
        let is_break = |id| self.is(id, NodeKind::Element) && self.name_of(id) == b"br";
        stands_apart(id)
            || self
                .fact(id)
                .previous
                .is_some_and(|previous| stands_apart(previous) || is_break(previous))
    }

    /// Whether an empty line is after a node.
    fn has_empty_line_after(&self, id: u32) -> bool {
        self.fact(id).next.is_some_and(|next| {
            breaks_between(self.source, self.node(id).end, self.node(next).start) > 1
        })
    }

    fn hard(&mut self, previous: u32) {
        let is_apart = self.has_empty_line_after(previous);
        self.doc.hard_line(is_apart);
    }

    pub(super) fn children(&mut self, id: u32) {
        let children = self.fact(id).children.clone();
        if self.breaks_children(id) {
            self.doc.break_parent();
            for (index, &child) in children.iter().enumerate() {
                if let Some(index) = index.checked_sub(1) {
                    let previous = children[index];
                    match self.between(previous, child) {
                        Between::Nothing => {}
                        Between::Space => self.word(" "),
                        _ => self.hard(previous),
                    }
                }
                self.child(child);
            }
            return;
        }
        let mut last_group = None;
        for &child in &children {
            last_group = self.child_with_lines(child, last_group);
        }
    }

    /// Writes a child and the lines around it that are its own. Returns its group.
    fn child_with_lines(&mut self, id: u32, last_group: Option<Id>) -> Option<Id> {
        let (previous, next) = (self.fact(id).previous, self.fact(id).next);
        let before = previous.map_or(Between::Nothing, |previous| self.between(previous, id));
        let after = next.map_or(Between::Nothing, |next| self.between(id, next));
        if self.is_text_like(id) {
            if let Some(previous) = previous.filter(|&previous| self.is_text_like(previous))
                && before != Between::Nothing
            {
                if self.has_empty_line_after(previous) || before == Between::Hard {
                    self.hard(previous);
                } else {
                    self.doc.line(before == Between::Line, When::ALWAYS);
                }
            }
            self.child(id);
            return None;
        }
        let mut leads = Between::Nothing;
        if let Some(previous) = previous
            && before != Between::Nothing
        {
            let is_apart = before != Between::Space && self.has_empty_line_after(previous);
            if is_apart || before == Between::Hard {
                self.hard(previous);
            } else {
                leads = before;
            }
        }
        self.doc.open(Group::Fits);
        if leads != Between::Nothing && leads != Between::Space {
            match last_group {
                Some(group) => self.doc.line(false, When::group(group, FLAT | HUG)),
                None => self.doc.line(leads == Between::Line, When::ALWAYS),
            }
        }
        let group = self.doc.open(Group::Fits);
        self.child(id);
        let mut has_hard_line = false;
        match after {
            Between::Nothing => {}
            Between::Space => self.word(" "),
            _ if self.has_empty_line_after(id) || after == Between::Hard => {
                has_hard_line = next.is_some_and(|next| self.is_text_like(next));
            }
            _ => self.doc.line(after == Between::Line, When::ALWAYS),
        }
        self.doc.close();
        self.doc.close();
        if has_hard_line {
            self.hard(id);
        }
        Some(group)
    }

    fn child(&mut self, id: u32) {
        let node = self.node(id).clone();
        if self
            .fact(id)
            .previous
            .is_some_and(|previous| self.is_off_marker(previous))
        {
            self.prefix(id);
            let marks = self.fact(id).previous.map_or(0, |previous| {
                if self.takes_start_of_next(previous) {
                    node.name.end - node.start
                } else {
                    0
                }
            });
            let end = if self.gives_end_away(id) {
                1 + usize::from(self.is_self_closing(id))
            } else {
                0
            };
            self.copy(node.start + marks..node.end - end);
            return self.suffix(id);
        }
        match node.kind {
            NodeKind::Element => self.nested_element(id, node.start),
            NodeKind::Expression => self.interpolation(id),
            NodeKind::Text => self.text(id),
            _ => {
                self.prefix(id);
                self.copy(node.start..node.end);
                self.suffix(id);
            }
        }
    }

    fn nested_element(&mut self, id: u32, start: usize) {
        if self.enter(start) {
            self.element(id);
            self.leave();
        }
    }

    fn interpolation(&mut self, id: u32) {
        self.opening_start(id);
        let inner = self.node(id).inner.clone();
        if is_blank(self.slice(&inner)) {
            self.copy(inner);
        } else {
            self.indented(|layout| {
                layout.line();
                layout.code(inner, Form::Action, b'"');
            });
            let next = self.fact(id).next;
            if next.is_some_and(|next| self.takes_end_of_previous(next)) {
                self.word(" ");
            } else {
                self.line();
            }
        }
        self.closing_end(id);
    }

    fn text(&mut self, id: u32) {
        let range = self.node(id).start..self.node(id).end;
        let words: Vec<_> = words(self.source, range).collect();
        self.doc.open(Group::Fill);
        for (index, word) in words.iter().enumerate() {
            if index > 0 {
                self.group(Group::Separator, Layout::line);
            }
            self.doc.open(Group::Item);
            if index == 0 {
                self.prefix(id);
            }
            self.copy(word.clone());
            if index + 1 == words.len() {
                self.suffix(id);
            }
            self.doc.close();
        }
        self.doc.close();
    }
}
