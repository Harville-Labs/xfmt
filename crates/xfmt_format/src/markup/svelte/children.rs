use xfmt_syntax::NodeKind;

use super::super::{
    elements::{is_block, is_component, is_html},
    layout::{Layout, Space},
    text::{newlines_after, newlines_before, trimmed, words},
};
use crate::typescript::Group;

/// How a node takes part in the lines around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Text,
    /// Space around it doesn't show.
    Block,
    /// Space around it shows, so a line can only break where there is some.
    Inline,
    /// Like `Inline`, but lines don't break right next to it.
    Other,
}

impl Layout<'_> {
    pub(super) fn is_html_element(&self, id: u32) -> bool {
        self.is(id, NodeKind::Element) && is_html(self.name_of(id))
    }

    pub(super) fn is_block_element(&self, id: u32) -> bool {
        self.is_html_element(id) && is_block(self.name_of(id))
    }

    fn role(&self, id: u32) -> Role {
        let node = self.node(id);
        let name = self.name_of(id);
        match node.kind {
            NodeKind::Text => Role::Text,
            NodeKind::Expression => Role::Inline,
            NodeKind::Tag if matches!(name, b"html" | b"render") => Role::Inline,
            NodeKind::Element if is_html(name) => {
                if is_block(name) {
                    Role::Block
                } else {
                    Role::Inline
                }
            }
            NodeKind::Element => {
                let is_inline = is_component(name)
                    || matches!(
                        name,
                        b"slot" | b"svelte:component" | b"svelte:element" | b"svelte:self"
                    );
                if is_inline { Role::Inline } else { Role::Other }
            }
            _ => Role::Other,
        }
    }

    /// Writes the nodes in another one. The space at both ends is written by the caller.
    pub(super) fn children(&mut self, parent: u32) {
        let children: Vec<u32> = self.markup.children(parent).collect();
        self.siblings(&children);
    }

    /// Writes nodes at the top of a file, without the space around them.
    pub(in super::super) fn part(&mut self, nodes: &[u32]) {
        let (Some(&first), Some(&last)) = (nodes.first(), nodes.last()) else {
            return;
        };
        self.trim_start(first);
        self.trim_end(last);
        self.siblings(nodes);
    }

    /// Writes nodes that follow each other.
    pub(super) fn siblings(&mut self, nodes: &[u32]) {
        let is_filled = |id: &u32| !self.text_of(*id).is_empty();
        let children: Vec<u32> = nodes.iter().copied().filter(is_filled).collect();
        if self.space == Space::Exact {
            for (index, &id) in children.iter().enumerate() {
                let is_off = index > 0 && self.is_off_marker(children[index - 1]);
                if is_off || self.is(id, NodeKind::Text) {
                    self.copy(self.node(id).start..self.node(id).end);
                } else {
                    self.child(id);
                }
            }
            return;
        }
        let mut off = Off::default();
        let mut takes_space = false;
        for (index, &id) in children.iter().enumerate() {
            let previous = index.checked_sub(1).map(|index| children[index]);
            let next = children.get(index + 1).copied();
            let is_edge = previous.is_none() || next.is_none();
            match self.role(id) {
                Role::Text if self.space == Space::Styled => {
                    let is_code =
                        |id: Option<u32>| id.is_some_and(|id| self.is(id, NodeKind::Expression));
                    self.styled_text(id, (is_code(previous), is_code(next)));
                }
                Role::Text => {
                    takes_space = !is_edge && self.text_between(previous, id, next);
                    if self.is_blank_text(id) {
                        self.space(self.text_of(id));
                    } else if off.takes(self, id) {
                        self.copy(self.node(id).start..self.node(id).end);
                    } else {
                        self.text(id);
                    }
                    continue;
                }
                Role::Block => {
                    let has_line = previous.is_some_and(|previous| {
                        !self.is_block_element(previous)
                            && (takes_space || !self.ends_with_space(previous))
                    });
                    if has_line {
                        self.soft_line();
                    }
                    self.child_or_copy(id, &mut off);
                    if next.is_some_and(|next| {
                        self.has_line_after_block(next, children.get(index + 2).copied())
                    }) {
                        self.soft_line();
                    }
                }
                Role::Inline => {
                    let has_line = self.space == Space::Joined
                        && index + 2 < children.len()
                        && next.is_some_and(|next| {
                            self.starts_with_space(next)
                                && !self.is_blank_text(next)
                                && newlines_before(self.text_of(next)) == 0
                        });
                    if has_line {
                        self.doc.open(Group::Fits);
                    }
                    if takes_space {
                        self.group(Group::Fits, |layout| {
                            layout.line();
                            layout.child_or_copy(id, &mut off);
                        });
                    } else {
                        self.child_or_copy(id, &mut off);
                    }
                    if has_line && let Some(next) = next {
                        self.line();
                        self.doc.close();
                        self.trim_start(next);
                    }
                }
                Role::Other => self.child_or_copy(id, &mut off),
            }
            takes_space = false;
        }
        let has_block = children.iter().any(|&id| self.is_block_element(id));
        if children.len() > 1 && has_block {
            self.doc.break_parent();
        }
    }

    fn child_or_copy(&mut self, id: u32, off: &mut Off) {
        if off.takes(self, id) {
            self.copy(self.node(id).start..self.node(id).end);
        } else {
            self.child(id);
        }
    }

    fn has_line_after_block(&self, next: u32, after: Option<u32>) -> bool {
        if !self.is(next, NodeKind::Text) {
            return true;
        }
        let has_text =
            !self.is_blank_text(next) || after.is_some_and(|id| self.role(id) == Role::Inline);
        has_text && newlines_before(self.text_of(next)) == 0
    }

    /// Takes the space off a text where the nodes around it write it. Returns whether the next one
    /// has to.
    fn text_between(&mut self, previous: Option<u32>, id: u32, next: Option<u32>) -> bool {
        let is_after_block = previous.is_some_and(|id| self.is_block_element(id));
        if is_after_block
            && self.starts_with_space(id)
            && !self.is_blank_text(id)
            && newlines_before(self.text_of(id)) == 0
        {
            self.trim_start(id);
        }
        let Some(next) = next.filter(|_| self.ends_with_space(id)) else {
            return false;
        };
        let most = match self.role(next) {
            Role::Inline => 0,
            Role::Block => 1,
            _ => return false,
        };
        if newlines_after(self.text_of(id)) > most {
            return false;
        }
        self.trim_end(id);
        !is_after_block
    }

    fn child(&mut self, id: u32) {
        let node = self.node(id).clone();
        self.nested(node.start, |layout| match node.kind {
            NodeKind::Element => layout.element(id),
            NodeKind::Expression | NodeKind::Tag => layout.tag(&node),
            NodeKind::Block => layout.block(id),
            _ => layout.copy(node.start..node.end),
        });
    }

    /// Writes a text whose space shows. The compiler still joins it next to anything that is not an
    /// expression.
    fn styled_text(&mut self, id: u32, (is_after_code, is_before_code): (bool, bool)) {
        let node = self.node(id);
        let all = node.start..node.end;
        let inner = trimmed(self.source, all.clone());
        if inner.is_empty() {
            if is_after_code && is_before_code {
                self.copy(all);
            } else {
                self.space(self.text_of(id));
            }
            return;
        }
        if is_after_code {
            self.copy(all.start..inner.start);
        } else {
            self.space(self.slice(&(all.start..inner.start)));
        }
        self.copy(inner.clone());
        if is_before_code {
            self.copy(inner.end..all.end);
        } else {
            self.space(self.slice(&(inner.end..all.end)));
        }
    }

    fn text(&mut self, id: u32) {
        let text = self.text_of(id);
        let range = self.node(id).start..self.node(id).end;
        let (before, after) = (newlines_before(text), newlines_after(text));
        if before > 0 {
            self.doc.hard_line(before > 1);
        }
        let starts_apart = before == 0 && self.starts_with_space(id);
        let ends_apart = after == 0 && self.ends_with_space(id);
        self.group(Group::Fill, |layout| {
            if starts_apart {
                layout.group(Group::Item, |_| {});
            }
            for (index, word) in words(layout.source, range).enumerate() {
                if index > 0 || starts_apart {
                    layout.group(Group::Separator, Layout::line);
                }
                layout.group(Group::Item, |layout| layout.copy(word));
            }
            if ends_apart {
                layout.group(Group::Separator, Layout::line);
                layout.group(Group::Item, |_| {});
            }
        });
        if after > 0 {
            self.doc.hard_line(after > 1);
        }
    }
}

/// Which nodes keep the layout they have.
#[derive(Default)]
struct Off {
    /// Whether the next node does.
    is_next: bool,
    /// Whether all of them do, up to a comment that ends it.
    is_range: bool,
}

impl Off {
    /// Whether this node keeps its layout.
    fn takes(&mut self, layout: &Layout, id: u32) -> bool {
        self.is_range &= !layout.ends_off(id);
        let is_off = std::mem::take(&mut self.is_next) || self.is_range;
        self.is_next = layout.is_off_marker(id);
        self.is_range |= layout.starts_off(id);
        is_off
    }
}
