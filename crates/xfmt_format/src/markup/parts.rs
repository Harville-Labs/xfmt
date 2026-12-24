use xfmt_syntax::{Markup, Node, NodeKind};

use super::{
    layout::{comment_text, switches_off},
    text::{is_blank, newlines, newlines_after, newlines_before, space_after, space_before},
};
use crate::Unformattable;

/// What the top of a file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Part {
    Markup(Vec<u32>),
    /// A script, a style or the options, which belong to no place in the markup.
    Hoisted(u32),
    /// A comment that belongs to the part next to it, or a part that keeps its layout.
    Copied(u32),
}

/// A node at the top of a file.
struct Top {
    id: u32,
    role: Role,
    has_space_before: bool,
    /// Whether an empty line is before it.
    is_apart: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Markup,
    Hoisted,
    /// A comment about the part after it.
    Heading,
    /// A comment that ends a region around the part before it.
    Ending,
}

/// Splits the top of a Svelte file. Every part comes with whether an empty line is before it.
pub(super) fn svelte_parts(
    source: &[u8],
    markup: &Markup,
) -> Result<Vec<(Part, bool)>, Unformattable> {
    let tops = tops(source, markup);
    let mut parts: Vec<(Part, bool)> = Vec::new();
    let mut has_markup = false;
    let mut is_joined = true;
    let mut index = 0;
    while let Some(top) = tops.get(index) {
        let previous = index.checked_sub(1).map(|index| tops[index].role);
        let is_tied = previous == Some(Role::Heading) || top.role == Role::Ending;
        let is_apart = index > 0 && (top.is_apart || !is_tied);
        is_joined &= !top.has_space_before;
        let node = &markup.nodes[top.id as usize];
        index += 1;
        if top.role != Role::Markup {
            let is_kept = previous == Some(Role::Heading)
                && switches_off(text_of(source, &markup.nodes[tops[index - 2].id as usize]));
            let part = if top.role == Role::Hoisted && !is_kept {
                Part::Hoisted(top.id)
            } else {
                Part::Copied(top.id)
            };
            parts.push((part, is_apart));
            continue;
        }
        let run = tops[index..]
            .iter()
            .take_while(|top| top.role == Role::Markup)
            .count();
        index += run;
        if has_markup && is_joined {
            return Err(Unformattable {
                offset: node.start,
                reason: "a script or style splits this markup, with no space around it",
            });
        }
        has_markup = true;
        is_joined = true;
        let last = tops[index - 1].id;
        let ids = markup.children(0).filter(|id| (top.id..=last).contains(id));
        parts.push((Part::Markup(ids.collect()), is_apart));
    }
    Ok(parts)
}

fn tops(source: &[u8], markup: &Markup) -> Vec<Top> {
    let mut tops: Vec<Top> = Vec::new();
    let (mut has_space, mut lines) = (false, 0);
    for id in markup.children(0) {
        let node = &markup.nodes[id as usize];
        let text = text_of(source, node);
        let is_text = node.kind == NodeKind::Text;
        if is_text && is_blank(text) {
            (has_space, lines) = (true, lines + newlines(text));
            continue;
        }
        if is_text {
            has_space |= space_before(text) > 0;
            lines += newlines_before(text);
        }
        let follows_hoisted = tops.last().is_some_and(|top| top.role == Role::Hoisted);
        let role = if is_hoisted(source, node) {
            Role::Hoisted
        } else if follows_hoisted && ends_region(node, text) {
            Role::Ending
        } else {
            Role::Markup
        };
        tops.push(Top {
            id,
            role,
            has_space_before: has_space,
            is_apart: lines > 1,
        });
        has_space = is_text && space_after(text) > 0;
        lines = if is_text { newlines_after(text) } else { 0 };
    }
    for index in (1..tops.len()).rev() {
        let is_about_part = matches!(tops[index].role, Role::Hoisted | Role::Heading);
        let comment = &markup.nodes[tops[index - 1].id as usize];
        let is_free = tops[index - 1].role == Role::Markup && comment.kind == NodeKind::Comment;
        if is_about_part && is_free && !ends_range(source, comment) {
            tops[index - 1].role = Role::Heading;
        }
    }
    tops
}

fn text_of<'a>(source: &'a [u8], node: &Node) -> &'a [u8] {
    &source[node.start..node.end]
}

fn is_hoisted(source: &[u8], node: &Node) -> bool {
    let name = &source[node.name.clone()];
    node.kind == NodeKind::Element && matches!(name, b"script" | b"style" | b"svelte:options")
}

fn ends_region(node: &Node, text: &[u8]) -> bool {
    let is_end = |comment: &[u8]| {
        let mark = comment.strip_prefix(b"#").map(<[u8]>::trim_ascii_start);
        mark.is_some_and(|mark| mark.to_ascii_lowercase().starts_with(b"endregion"))
    };
    node.kind == NodeKind::Comment && is_end(comment_text(text))
}

fn ends_range(source: &[u8], comment: &Node) -> bool {
    let text = comment_text(text_of(source, comment));
    matches!(text, b"prettier-ignore-start" | b"prettier-ignore-end")
}
