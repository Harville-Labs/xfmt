use xfmt_syntax::{Attribute, AttributeKind, NodeKind};

use super::super::{
    layout::{Layout, Space},
    space::space_in,
    text::newlines_before,
};
use crate::typescript::Group;

/// The space at one end of the content of an element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    Nothing,
    Soft,
    Line,
    Hard,
}

impl Layout<'_> {
    pub(super) fn element(&mut self, id: u32) {
        let attributes = self.attributes_of(id);
        let space = space_in(self.source, &self.markup, self.keeping_names, id);
        self.with_space(space, |layout| {
            layout.group(Group::Fits, |layout| layout.element_inside(id, &attributes));
        });
    }

    fn element_inside(&mut self, id: u32, attributes: &[Attribute]) {
        let node = self.node(id).clone();
        let name = self.name_of(id);
        let children: Vec<u32> = self.markup.children(id).collect();
        let is_empty = children.iter().all(|&child| self.is_blank_text(child));
        let has_line_comment = attributes
            .last()
            .is_some_and(|last| self.is_line_comment(last));
        let is_exact = self.space == Space::Exact;
        self.word("<");
        self.copy(node.name.clone());
        if node.is_void || is_empty && (node.is_closed || name == b"svelte:window") {
            self.attributes(id, |layout| {
                if !has_line_comment {
                    layout.dedented(Layout::line);
                }
            });
            return self.word("/>");
        }
        if node.is_raw && !is_exact {
            self.attributes(id, |layout| layout.end_of_attributes(attributes));
            self.word(">");
            self.copy(node.inner.clone());
            return self.closing_tag(id);
        }
        if node.is_raw && !node.inner.is_empty() {
            self.attributes(id, |_| {});
            return self.hugged(id, has_line_comment, |layout| {
                layout.copy(node.inner.clone())
            });
        }
        let is_block = self.is_block_element(id);
        let shows_end = self.flow.shows_end(id);
        let hugs = |has_space: bool, shows: bool| {
            let is_apart = is_block || name == b"svelte:boundary" || children.is_empty();
            let is_exact = is_exact || name == b"title" && !self.is_in_svg(id);
            !is_apart && (is_exact || shows) && !has_space || children.is_empty() && !is_block
        };
        let hugs_start = hugs(
            children
                .first()
                .is_some_and(|&first| self.starts_with_space(first)),
            false,
        );
        let hugs_end = hugs(
            children
                .last()
                .is_some_and(|&last| self.ends_with_space(last)),
            shows_end,
        );
        self.attributes(id, |layout| {
            if !(has_line_comment || hugs_start && !is_empty || is_exact) {
                layout.end_of_attributes(attributes);
            }
        });
        if children.is_empty() && !is_block {
            self.group(Group::Fits, |layout| {
                layout.soft_line();
                layout.group(Group::Fits, |layout| {
                    layout.word(">");
                    layout.open_closing_tag(id);
                });
            });
            return self.word(">");
        }
        if is_empty {
            self.word(">");
            if is_exact {
                self.children(id);
            } else if !children.is_empty() && !is_block && self.is_html_element(id) {
                self.line();
            }
            return self.closing_tag(id);
        }
        if hugs_start && hugs_end {
            return self.hugged(id, has_line_comment, |layout| layout.children(id));
        }
        let (start, end) = self.edges(id, &children);
        if !hugs_start && !is_exact {
            self.trim_start(children[0]);
        }
        if !hugs_end && !is_exact {
            self.trim_end(children[children.len() - 1]);
        }
        if hugs_start {
            self.indented(|layout| {
                if !has_line_comment {
                    layout.soft_line();
                }
                layout.group(Group::Fits, |layout| {
                    layout.word(">");
                    layout.children(id);
                });
            });
            self.edge(end);
            return self.closing_tag(id);
        }
        self.word(">");
        if hugs_end {
            self.indented(|layout| {
                layout.edge(start);
                layout.group(Group::Fits, |layout| {
                    layout.children(id);
                    layout.open_closing_tag(id);
                });
            });
            self.soft_line();
            return self.word(">");
        }
        self.indented(|layout| {
            layout.edge(start);
            layout.children(id);
        });
        self.edge(end);
        self.closing_tag(id);
    }

    /// Writes content that touches both tags, so that lines can only break inside the tags.
    fn hugged(&mut self, id: u32, is_on_own_line: bool, content: impl FnOnce(&mut Self)) {
        self.group(Group::Fits, |layout| {
            layout.indented(|layout| {
                if !is_on_own_line {
                    layout.soft_line();
                }
                layout.group(Group::Fits, |layout| {
                    layout.word(">");
                    content(layout);
                    layout.open_closing_tag(id);
                });
            });
        });
        self.soft_line();
        self.word(">");
    }

    fn is_in_svg(&self, id: u32) -> bool {
        let mut at = self.node(id).parent;
        while let Some(node) = self.markup.get(at) {
            if node.kind == NodeKind::Element && self.name_of(at) == b"svg" {
                return true;
            }
            at = node.parent;
        }
        false
    }

    fn edges(&self, id: u32, children: &[u32]) -> (Edge, Edge) {
        if self.space == Space::Exact {
            return (Edge::Nothing, Edge::Nothing);
        }
        let (first, last) = (children[0], children[children.len() - 1]);
        let is_inline =
            self.flow.shows_end(id) || !self.is_block_element(id) && self.is_html_element(id);
        let ends_with_space = self.ends_with_space(last);
        if self.is(first, NodeKind::Text)
            && newlines_before(self.text_of(first)) > 0
            && first != last
            && (!is_inline || ends_with_space)
        {
            return (Edge::Hard, Edge::Hard);
        }
        let edge = |has_space| {
            if is_inline && has_space {
                Edge::Line
            } else {
                Edge::Soft
            }
        };
        (edge(self.starts_with_space(first)), edge(ends_with_space))
    }

    fn edge(&mut self, edge: Edge) {
        match edge {
            Edge::Nothing => {}
            Edge::Soft => self.soft_line(),
            Edge::Line => self.line(),
            Edge::Hard => self.doc.hard_line(false),
        }
    }

    fn open_closing_tag(&mut self, id: u32) {
        self.word("</");
        self.copy(self.node(id).name.clone());
    }

    fn closing_tag(&mut self, id: u32) {
        self.open_closing_tag(id);
        self.word(">");
    }

    fn end_of_attributes(&mut self, attributes: &[Attribute]) {
        let has_line_comment = attributes
            .last()
            .is_some_and(|last| self.is_line_comment(last));
        if !attributes.is_empty() && !has_line_comment {
            self.dedented(Layout::soft_line);
        }
    }

    pub(super) fn is_line_comment(&self, attribute: &Attribute) -> bool {
        attribute.kind == AttributeKind::Comment
            && self.source[attribute.start..].starts_with(b"//")
    }

    /// Writes `<a b>`.
    pub(in super::super) fn opening_tag(&mut self, id: u32) {
        let attributes = self.attributes_of(id);
        self.word("<");
        self.copy(self.node(id).name.clone());
        self.attributes(id, |layout| layout.end_of_attributes(&attributes));
        self.word(">");
    }

    fn attributes(&mut self, id: u32, end: impl FnOnce(&mut Self)) {
        let attributes = self.attributes_of(id);
        let is_html = self.is_html_element(id);
        self.indented(|layout| {
            layout.group(Group::Fits, |layout| {
                for attribute in &attributes {
                    layout.line();
                    layout.attribute(attribute, is_html);
                    if layout.is_line_comment(attribute) {
                        layout.doc.break_parent();
                    }
                }
                if attributes
                    .last()
                    .is_some_and(|last| layout.is_line_comment(last))
                {
                    layout.dedented(|layout| layout.doc.hard_line(false));
                }
                end(layout);
            });
        });
    }
}
