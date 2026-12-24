use memchr::memmem;
use xfmt_syntax::{Markup, NodeKind};

use super::super::{
    elements::{is_block, is_html},
    space::{inline_names, is_inline},
    text::{is_blank, is_space},
};

const RUNES: [&[u8]; 13] = [
    b"$props(",
    b"$props.id(",
    b"$state(",
    b"$state<",
    b"$state.raw",
    b"$derived(",
    b"$derived<",
    b"$derived.by",
    b"$effect(",
    b"$effect.pre(",
    b"$bindable(",
    b"$inspect(",
    b"$host(",
];

/// How the elements of a file take part in the lines of the page.
#[derive(Debug, Default)]
pub(in super::super) struct Flow {
    is_block: Vec<bool>,
    shows_end: Vec<bool>,
}

impl Flow {
    pub(in super::super) fn of(source: &[u8], markup: &Markup) -> Self {
        let names = inline_names(source, markup);
        let ids = 0..markup.nodes.len() as u32;
        let is_block = ids.clone().map(|id| {
            let node = &markup.nodes[id as usize];
            let name = &source[node.name.clone()];
            let is_usual = node.kind == NodeKind::Element && is_html(name) && is_block(name);
            is_usual && !is_inline(source, markup, &names, id)
        });
        let mut flow = Self {
            is_block: is_block.collect(),
            shows_end: vec![false; markup.nodes.len()],
        };
        if !needs_svelte_5(source, markup) {
            let mut is_followed = vec![true; markup.nodes.len()];
            let is_text = |id: u32| {
                matches!(
                    markup.nodes[id as usize].kind,
                    NodeKind::Text | NodeKind::Comment
                )
            };
            for id in ids.filter(|&id| !is_text(id)) {
                is_followed[id as usize] = flow.is_followed(source, markup, &is_followed, id);
                flow.shows_end[id as usize] =
                    is_followed[id as usize] && flow.has_visible_end(source, markup, id);
            }
        }
        flow
    }

    /// Whether space around an element doesn't show.
    pub(in super::super) fn is_block(&self, id: u32) -> bool {
        self.is_block.get(id as usize).is_some_and(|&is| is)
    }

    /// Whether space at the end of an element shows. Svelte 4 keeps it, and Svelte 5 removes it.
    pub(in super::super) fn shows_end(&self, id: u32) -> bool {
        self.shows_end.get(id as usize).is_some_and(|&shows| shows)
    }

    fn has_visible_end(&self, source: &[u8], markup: &Markup, id: u32) -> bool {
        let node = &markup.nodes[id as usize];
        let name = &source[node.name.clone()];
        let trims = matches!(
            name,
            b"button" | b"select" | b"option" | b"title" | b"script" | b"style"
        );
        let last = markup.get(node.last);
        node.kind == NodeKind::Element
            && (is_html(name) && !trims || name == b"svelte:element")
            && !self.is_block(id)
            && last.is_some()
            && !self.is_block(node.last)
    }

    /// Whether something can follow a node on its line. Parents come before their children.
    fn is_followed(&self, source: &[u8], markup: &Markup, known: &[bool], id: u32) -> bool {
        let node = &markup.nodes[id as usize];
        let mut next = node.next;
        while let Some(sibling) = markup.get(next) {
            let is_empty = match sibling.kind {
                NodeKind::Comment => true,
                NodeKind::Text => is_blank(&source[sibling.start..sibling.end]),
                _ => false,
            };
            if !is_empty {
                return !self.is_block(next);
            }
            next = sibling.next;
        }
        let Some(parent) = markup.get(node.parent) else {
            return true;
        };
        let name = &source[parent.name.clone()];
        match parent.kind {
            NodeKind::Element if self.is_block(node.parent) => false,
            NodeKind::Element if is_html(name) => known[node.parent as usize],
            NodeKind::Block if name != b"each" => known[node.parent as usize],
            NodeKind::Branch => {
                let block = markup.get(parent.parent);
                block.is_none_or(|block| &source[block.name.clone()] == b"each")
                    || known[parent.parent as usize]
            }
            _ => true,
        }
    }
}

/// Whether a file has syntax that Svelte 4 can't read.
fn needs_svelte_5(source: &[u8], markup: &Markup) -> bool {
    markup.nodes.iter().any(|node| {
        let name = &source[node.name.clone()];
        match node.kind {
            NodeKind::Block => name == b"snippet",
            NodeKind::Tag => matches!(name, b"render" | b"attach"),
            NodeKind::Expression => {
                let code = source[node.inner.clone()].trim_ascii_start();
                [&b"const"[..], b"let"].into_iter().any(|word| {
                    let rest = code.strip_prefix(word).and_then(<[u8]>::first);
                    rest.copied().is_some_and(is_space)
                })
            }
            NodeKind::Element if name == b"script" => {
                let code = &source[node.inner.clone()];
                let has = |rune: &&[u8]| memmem::find(code, rune).is_some();
                RUNES.iter().any(has)
            }
            _ => false,
        }
    })
}
