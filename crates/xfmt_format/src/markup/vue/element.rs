use xfmt_syntax::NodeKind;

use super::{Display, Page, facts::breaks_between};
use crate::typescript::{BROKEN, Group, Id, When};

impl Page<'_, '_> {
    pub(in super::super) fn element(&mut self, id: u32) {
        self.doc.open(Group::Fits);
        let opening = self.opening_tag(id);
        if self.fact(id).is_kept {
            let inner = self.node(id).inner.clone();
            if !self.is_self_closing(id) {
                self.copy(inner);
            }
        } else if self.fact(id).children.is_empty() {
            if self.fact(id).is_blank && !self.fact(id).display.trims_content() {
                self.line();
            }
        } else {
            self.content(id, opening);
        }
        self.closing_tag(id);
        self.doc.close();
    }

    fn content(&mut self, id: u32, opening: Id) {
        let (Some(first), Some(last)) = (self.first(id), self.last(id)) else {
            return;
        };
        let (first_fact, last_fact) = (self.fact(first).clone(), self.fact(last).clone());
        let is_hugged = first == last
            && self.is(first, NodeKind::Expression)
            && (first_fact.shows_before, first_fact.has_space_before) == (true, false)
            && (last_fact.shows_after, last_fact.has_space_after) == (true, false);
        if self.breaks_content(id) {
            self.doc.break_parent();
        }
        let when = if is_hugged {
            When::group(opening, BROKEN)
        } else {
            When::ALWAYS
        };
        self.doc.indent(when);
        let has_line = first_fact.has_space_before && first_fact.shows_before;
        self.doc.line(has_line && !is_hugged, when);
        self.children(id);
        self.doc.dedent(when);
        let has_line = last_fact.has_space_after && last_fact.shows_after;
        if self.gives_end_away(id) {
            if has_line {
                self.word(" ");
            }
            return;
        }
        self.doc.line(has_line && !is_hugged, when);
    }

    /// Whether every child starts on a line of its own.
    pub(super) fn breaks_children(&self, id: u32) -> bool {
        let is_list = matches!(
            self.name_of(id),
            b"html" | b"head" | b"ul" | b"ol" | b"select"
        );
        self.is(id, NodeKind::Element)
            && (is_list || self.fact(id).display == Display::Table)
            && !self.fact(id).children.is_empty()
    }

    fn breaks_content(&self, id: u32) -> bool {
        let children = &self.fact(id).children;
        let has_nested = children.iter().any(|&child| {
            let grandchildren = self.fact(child).children.iter();
            grandchildren
                .copied()
                .any(|grandchild| !self.is(grandchild, NodeKind::Text))
        });
        let is_lone_on_its_line = matches!(**children, [only] if {
            let fact = self.fact(only);
            !self.is(only, NodeKind::Text)
                && self.starts_line(only)
                && (!fact.shows_after || self.ends_line(only))
        });
        self.breaks_children(id) || self.name_of(id) == b"body" || has_nested || is_lone_on_its_line
    }

    /// Whether a line break is between a node and what is before it.
    pub(super) fn starts_line(&self, id: u32) -> bool {
        let node = self.node(id);
        let before = match self.fact(id).previous {
            Some(previous) => self.node(previous).end,
            None => self.markup.nodes[node.parent as usize].inner.start,
        };
        self.fact(id).has_space_before && breaks_between(self.source, before, node.start) > 0
    }

    pub(super) fn ends_line(&self, id: u32) -> bool {
        let node = self.node(id);
        let after = match self.fact(id).next {
            Some(next) => self.node(next).start,
            None => self.markup.nodes[node.parent as usize].inner.end,
        };
        self.fact(id).has_space_after && breaks_between(self.source, node.end, after) > 0
    }
}
