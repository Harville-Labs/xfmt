use std::ops::Range;

use super::{Malformed, tag::Tag};

/// Stands for a node that isn't there.
pub const NO_NODE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// Holds everything in the file.
    Root,
    Text,
    Comment,
    /// `<!doctype html>`
    Declaration,
    Element,
    /// `{a}` in Svelte, or `{{ a }}` in Vue.
    Expression,
    /// `{@html a}`, or `{const a = 1}`, which has no name.
    Tag,
    /// `{#if a}` up to `{/if}`. What it holds are its branches.
    Block,
    /// `{#if a}` or `{:else}`, and the markup after it.
    Branch,
}

/// A piece of markup, by its places in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub kind: NodeKind,
    pub start: usize,
    pub end: usize,
    /// Without the `<`, `@`, `#` or `:` before it.
    pub name: Range<usize>,
    /// What is between the tags of an element, or in the braces after the name.
    pub inner: Range<usize>,
    /// Where the markup in a branch starts.
    pub head_end: usize,
    /// Whether the content of an element is text, whatever it looks like.
    pub is_raw: bool,
    /// Whether an element ends with `/>`.
    pub is_closed: bool,
    /// Whether an element never has content or a closing tag, such as `<br>`.
    pub is_void: bool,
    /// Which of the attributes in the tree belong to an element.
    pub attributes: Range<usize>,
    pub parent: u32,
    pub previous: u32,
    pub next: u32,
    pub first: u32,
    pub last: u32,
}

impl Node {
    fn new(kind: NodeKind, start: usize, end: usize) -> Self {
        Self {
            kind,
            start,
            end,
            name: start..start,
            inner: start..start,
            head_end: start,
            is_raw: false,
            is_closed: false,
            is_void: false,
            attributes: 0..0,
            parent: NO_NODE,
            previous: NO_NODE,
            next: NO_NODE,
            first: NO_NODE,
            last: NO_NODE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttributeKind {
    /// `a`, `a="b"` or `a={b}`.
    Named,
    /// `{a}`, `{...a}` or `{@attach a}`.
    Braced,
    Comment,
}

/// An attribute of an element, by its places in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub kind: AttributeKind,
    pub start: usize,
    pub end: usize,
    pub name: Range<usize>,
    /// Without the quotes around it.
    pub value: Option<Range<usize>>,
    pub quote: Option<u8>,
    /// Which of the expressions in the tree are in the value.
    pub expressions: Range<usize>,
}

/// Everything in the markup of a file. The first node is the root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Markup {
    pub nodes: Vec<Node>,
    pub attributes: Vec<Attribute>,
    /// The expressions in values of attributes, with their braces.
    pub expressions: Vec<Range<usize>>,
}

impl Markup {
    pub fn get(&self, id: u32) -> Option<&Node> {
        self.nodes.get(id as usize)
    }

    pub fn attributes_of(&self, node: &Node) -> &[Attribute] {
        &self.attributes[node.attributes.clone()]
    }

    /// The nodes directly in another one, in order.
    pub fn children(&self, id: u32) -> impl Iterator<Item = u32> {
        let first = self.get(id).map_or(NO_NODE, |node| node.first);
        std::iter::successors(Some(first), |&id| self.get(id).map(|node| node.next))
            .take_while(|&id| id != NO_NODE)
    }
}

/// Builds the tree while the reader walks through the file.
#[derive(Debug)]
pub(super) struct Builder {
    pub(super) markup: Markup,
    parents: Vec<u32>,
    text_start: usize,
}

impl Builder {
    pub(super) fn new(length: usize) -> Self {
        let markup = Markup {
            nodes: vec![Node::new(NodeKind::Root, 0, length)],
            attributes: Vec::new(),
            expressions: Vec::new(),
        };
        Self {
            markup,
            parents: vec![0],
            text_start: 0,
        }
    }

    fn parent(&self) -> u32 {
        self.parents.last().copied().unwrap_or(0)
    }

    /// Adds the text before `start`, if there is any.
    fn text(&mut self, start: usize) {
        if self.text_start < start {
            let node = Node::new(NodeKind::Text, self.text_start, start);
            self.link(node);
        }
    }

    fn link(&mut self, mut node: Node) -> u32 {
        let id = self.markup.nodes.len() as u32;
        let parent = self.parent();
        let last = self.markup.nodes[parent as usize].last;
        (node.parent, node.previous) = (parent, last);
        match self.markup.nodes.get_mut(last as usize) {
            Some(previous) => previous.next = id,
            None => self.markup.nodes[parent as usize].first = id,
        }
        self.markup.nodes[parent as usize].last = id;
        self.markup.nodes.push(node);
        id
    }

    pub(super) fn leaf(&mut self, kind: NodeKind, start: usize, end: usize) {
        self.text(start);
        self.link(Node::new(kind, start, end));
        self.text_start = end;
    }

    /// Adds what is in braces, which are `width` bytes on each side.
    pub(super) fn braced(&mut self, name: Range<usize>, width: usize, start: usize, end: usize) {
        let kind = if name.is_empty() {
            NodeKind::Expression
        } else {
            NodeKind::Tag
        };
        self.text(start);
        let inner = name.end.max(start + width)..end - width;
        self.link(Node {
            name,
            inner,
            ..Node::new(kind, start, end)
        });
        self.text_start = end;
    }

    /// Adds an element without content, or opens one that has some.
    pub(super) fn element(&mut self, start: usize, name: Range<usize>, tag: Tag, is_void: bool) {
        self.text(start);
        let first = self.markup.attributes.len();
        let expressions = self.markup.expressions.len();
        self.markup.expressions.extend(tag.expressions);
        let attributes = tag.attributes.into_iter().map(|mut attribute| {
            attribute.expressions.start += expressions;
            attribute.expressions.end += expressions;
            attribute
        });
        self.markup.attributes.extend(attributes);
        let is_closed = tag.is_closed;
        let id = self.link(Node {
            name,
            inner: tag.end..tag.end,
            is_closed,
            is_void,
            attributes: first..self.markup.attributes.len(),
            ..Node::new(NodeKind::Element, start, tag.end)
        });
        self.text_start = tag.end;
        if !is_closed && !is_void {
            self.parents.push(id);
        }
    }

    /// Ends the element that was opened last, whose content is raw text.
    pub(super) fn raw(&mut self, end: usize, after: usize) {
        self.text_start = end;
        self.close(end, after);
        let last = self.markup.nodes[self.parent() as usize].last;
        self.markup.nodes[last as usize].is_raw = true;
    }

    /// Ends the element or block that was opened last. Its closing tag starts at `start`.
    pub(super) fn close(&mut self, start: usize, end: usize) {
        self.text(start);
        self.text_start = end;
        while self.parents.len() > 1
            && let Some(id) = self.parents.pop()
        {
            let node = &mut self.markup.nodes[id as usize];
            if node.kind == NodeKind::Branch {
                node.end = start;
                continue;
            }
            node.end = end;
            if node.kind == NodeKind::Element {
                node.inner.end = start;
            }
            return;
        }
    }

    pub(super) fn block(&mut self, start: usize, name: Range<usize>, end: usize) {
        self.text(start);
        let block = Node {
            name: name.clone(),
            ..Node::new(NodeKind::Block, start, end)
        };
        let id = self.link(block);
        self.parents.push(id);
        self.open_branch(start, name, end);
    }

    /// Ends one branch of a block and starts the next one.
    pub(super) fn branch(
        &mut self,
        start: usize,
        name: Range<usize>,
        end: usize,
    ) -> Result<(), Malformed> {
        self.text(start);
        let last = self.parent();
        if self.markup.nodes[last as usize].kind != NodeKind::Branch {
            return Err(Malformed {
                offset: start,
                reason: "this belongs to no block",
            });
        }
        self.markup.nodes[last as usize].end = start;
        self.parents.pop();
        self.open_branch(start, name, end);
        Ok(())
    }

    fn open_branch(&mut self, start: usize, name: Range<usize>, end: usize) {
        let id = self.link(Node {
            inner: name.end..end - 1,
            name,
            head_end: end,
            ..Node::new(NodeKind::Branch, start, end)
        });
        self.parents.push(id);
        self.text_start = end;
    }

    pub(super) fn finish(mut self) -> Markup {
        self.text(self.markup.nodes[0].end);
        self.markup
    }
}
