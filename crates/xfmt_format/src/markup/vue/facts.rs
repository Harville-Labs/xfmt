use xfmt_syntax::{Markup, NodeKind};

use super::super::{
    layout::Space,
    space::{is_inline, space_in},
};
use super::{
    super::text::{is_blank, newlines, space_after, space_before},
    display::Display,
};

/// What the layout of a node depends on, apart from the node itself.
#[derive(Debug, Clone, Default)]
pub(in super::super) struct Facts {
    /// The nodes in it, without the ones that are only space.
    pub(super) children: Vec<u32>,
    pub(super) previous: Option<u32>,
    pub(super) next: Option<u32>,
    pub(super) display: Display,
    /// Whether its content is copied.
    pub(super) is_kept: bool,
    pub(super) has_space_before: bool,
    pub(super) has_space_after: bool,
    /// Whether space there would show on the page.
    pub(super) shows_before: bool,
    pub(super) shows_after: bool,
    /// Whether the element holds nothing but space.
    pub(super) is_blank: bool,
}

/// The classes and elements that the styles of the file give another kind of space.
#[derive(Debug, Clone, Copy)]
pub(in super::super) struct Names<'a> {
    pub(in super::super) keeping: &'a [Vec<u8>],
    pub(in super::super) inline: &'a [Vec<u8>],
}

/// Finds the facts about every node, and takes the space off the ends of texts.
pub(in super::super) fn facts(source: &[u8], markup: &mut Markup, names: &Names) -> Vec<Facts> {
    let mut facts = vec![Facts::default(); markup.nodes.len()];
    let mut is_in_svg = vec![false; markup.nodes.len()];
    let mut is_styled = vec![false; markup.nodes.len()];
    for id in 0..markup.nodes.len() {
        let node = &markup.nodes[id];
        let name = &source[node.name.clone()];
        let (is_drawn, is_in_styled) = match markup.get(node.parent) {
            Some(_) => {
                let parent = node.parent as usize;
                (is_in_svg[parent], is_styled[parent])
            }
            None => (false, false),
        };
        if node.kind == NodeKind::Element {
            is_in_svg[id] = name == b"svg" || is_drawn && name != b"foreignObject";
            let has_pre = markup
                .attributes_of(node)
                .iter()
                .any(|attribute| &source[attribute.name.clone()] == b"v-pre");
            let space = space_in(source, markup, names.keeping, id as u32);
            facts[id].is_kept = node.is_raw || has_pre || space == Space::Exact;
            is_styled[id] = node.parent != 0 && (is_in_styled || space == Space::Styled);
            let is_inline = is_styled[id] || is_inline(source, markup, names.inline, id as u32);
            facts[id].display = match name {
                _ if node.parent == 0 => Display::Block,
                _ if is_inline => Display::Inline,
                b"svg" if !is_drawn => Display::InlineBlock,
                b"a" | b"textPath" | b"tspan" if is_drawn => Display::Inline,
                _ if is_drawn => Display::Block,
                _ => Display::of(name),
            };
        }
        find_children(source, markup, id, &mut facts);
    }
    for id in 0..markup.nodes.len() {
        find_space(markup, id, &mut facts);
        merge_plain_elements(source, markup, id, &mut facts);
    }
    facts
}

fn find_children(source: &[u8], markup: &mut Markup, id: usize, facts: &mut [Facts]) {
    if facts[id].is_kept {
        return;
    }
    let all: Vec<u32> = markup.children(id as u32).collect();
    let mut children: Vec<u32> = Vec::with_capacity(all.len());
    let mut has_space = false;
    for child in all {
        let node = &mut markup.nodes[child as usize];
        let text = &source[node.start..node.end];
        let is_text = node.kind == NodeKind::Text;
        if is_text && is_blank(text) {
            has_space = true;
        } else {
            has_space |= is_text && space_before(text) > 0;
            facts[child as usize].has_space_before = has_space;
            facts[child as usize].previous = children.last().copied();
            children.push(child);
            has_space = is_text && space_after(text) > 0;
            if is_text {
                node.start += space_before(text);
                node.end -= space_after(text);
            }
        }
        if let Some(&last) = children.last() {
            facts[last as usize].has_space_after = has_space;
        }
        let count = children.len();
        if count > 1 {
            facts[children[count - 2] as usize].next = Some(children[count - 1]);
            facts[children[count - 2] as usize].has_space_after =
                facts[children[count - 1] as usize].has_space_before;
        }
    }
    facts[id].is_blank = children.is_empty() && has_space;
    facts[id].children = children;
}

fn is_text_or_code(markup: &Markup, id: u32) -> bool {
    matches!(
        markup.nodes[id as usize].kind,
        NodeKind::Text | NodeKind::Expression
    )
}

fn find_space(markup: &Markup, id: usize, facts: &mut [Facts]) {
    let parent = facts[id].display;
    let is_open = id != 0 && parent != Display::Hidden;
    let children = facts[id].children.clone();
    for (index, &child) in children.iter().enumerate() {
        let shows_edge = is_open && !parent.trims_content();
        let previous = index.checked_sub(1).map(|index| children[index]);
        let shows_before = previous.map_or(shows_edge, |previous| {
            is_text_or_code(markup, child) && is_text_or_code(markup, previous)
                || is_open
                    && !facts[previous as usize].display.is_block()
                    && !facts[child as usize].display.is_block()
        });
        facts[child as usize].shows_before = shows_before;
        if let Some(previous) = previous {
            facts[previous as usize].shows_after = shows_before;
        }
        if index + 1 == children.len() {
            facts[child as usize].shows_after = shows_edge;
        }
    }
}

/// Makes `a<b>c</b>d` a single text, as no line can break in it.
fn merge_plain_elements(source: &[u8], markup: &mut Markup, id: usize, facts: &mut [Facts]) {
    let is_text = |markup: &Markup, id: u32| markup.nodes[id as usize].kind == NodeKind::Text;
    let is_plain = |markup: &Markup, facts: &[Facts], id: u32| {
        let node = &markup.nodes[id as usize];
        let fact = &facts[id as usize];
        let text = &source[node.start..node.end];
        node.kind == NodeKind::Element
            && node.attributes.is_empty()
            && !fact.is_kept
            && matches!(*fact.children, [only] if is_text(markup, only))
            && !text.iter().any(u8::is_ascii_whitespace)
            && (fact.shows_before, fact.shows_after) == (true, true)
            && (fact.has_space_before, fact.has_space_after) == (false, false)
    };
    let children = std::mem::take(&mut facts[id].children);
    let mut merged: Vec<u32> = Vec::with_capacity(children.len());
    let mut index = 0;
    while let Some(&child) = children.get(index) {
        let next = children.get(index + 1).copied();
        if let (Some(&last), Some(next)) = (merged.last(), next)
            && is_text(markup, last)
            && is_text(markup, next)
            && is_plain(markup, facts, child)
        {
            markup.nodes[last as usize].end = markup.nodes[next as usize].end;
            let after = facts[next as usize].clone();
            let text = &mut facts[last as usize];
            text.has_space_after = after.has_space_after;
            text.shows_after = after.shows_after;
            text.next = after.next;
            if let Some(following) = after.next {
                facts[following as usize].previous = Some(last);
            }
            index += 2;
            continue;
        }
        merged.push(child);
        index += 1;
    }
    facts[id].children = merged;
}

/// How many line breaks are between two places with only space between them.
pub(super) fn breaks_between(source: &[u8], start: usize, end: usize) -> usize {
    source.get(start..end).map_or(0, newlines)
}
