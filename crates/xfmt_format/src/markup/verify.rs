use std::ops::Range;

use xfmt_syntax::{Attribute, AttributeKind, Markup, Node, NodeKind};

use super::{
    head::{EachHead, find_word},
    layout::Space,
    space::{keeping_names, space_in},
    svelte::Flow,
    text::{is_blank, space_after, space_before, trimmed, words},
};
use crate::{
    Unformattable,
    typescript::{Form, Fragments},
};

type File<'a> = (&'a [u8], &'a Markup);

struct Check<'a, 'b> {
    before: File<'a>,
    after: File<'a>,
    keeping_names: Vec<Vec<u8>>,
    flow: Flow,
    fragments: &'b mut Fragments,
}

/// A child to compare, and whether there is space before it.
struct Item {
    id: u32,
    has_space: bool,
}

/// Checks that the output has the same markup as the source, and shows the same on a page.
pub(super) fn same_meaning(
    before: File,
    after: File,
    fragments: &mut Fragments,
) -> Result<(), Unformattable> {
    let mut check = Check {
        before,
        after,
        keeping_names: keeping_names(before.0, before.1),
        flow: Flow::of(before.0, before.1),
        fragments,
    };
    check.children(0, 0, Space::Joined)
}

fn changed(offset: usize) -> Unformattable {
    Unformattable {
        offset,
        reason: "formatting would change what this markup means",
    }
}

impl Check<'_, '_> {
    fn children(&mut self, old: u32, new: u32, space: Space) -> Result<(), Unformattable> {
        let (olds, old_end) = items(self.before, old);
        let (news, new_end) = items(self.after, new);
        let start = self.before.1.nodes[old as usize].start;
        let shows_end = self.flow.shows_end(old);
        if olds.len() != news.len() {
            return Err(changed(start));
        }
        let parent = &self.before.1.nodes[old as usize];
        let is_branch = parent.kind == NodeKind::Branch;
        let mut follows_block = false;
        for (index, (old, new)) in olds.iter().zip(&news).enumerate() {
            let node = &self.before.1.nodes[old.id as usize];
            let is_block = self.is_block(old.id);
            let is_edge = index == 0 && !is_branch;
            let is_free = space != Space::Exact
                && (is_edge || is_block || follows_block || parent.start == node.start);
            if !is_free && old.has_space != new.has_space {
                return Err(changed(node.start));
            }
            follows_block = is_block;
            self.node(old.id, new.id, space)?;
        }
        if space == Space::Exact && raw_blanks(self.before, old) != raw_blanks(self.after, new)
            || space != Space::Exact
                && (is_branch && !follows_block || shows_end)
                && old_end != new_end
        {
            return Err(changed(start));
        }
        Ok(())
    }

    fn is_block(&self, id: u32) -> bool {
        let node = &self.before.1.nodes[id as usize];
        let name = &self.before.0[node.name.clone()];
        let is_hoisted = matches!(name, b"script" | b"style" | b"svelte:options");
        node.kind == NodeKind::Element && (is_hoisted || self.flow.is_block(id))
    }

    fn node(&mut self, old_id: u32, new_id: u32, space: Space) -> Result<(), Unformattable> {
        let old = &self.before.1.nodes[old_id as usize];
        let new = &self.after.1.nodes[new_id as usize];
        let fault = changed(old.start);
        let name = &self.before.0[old.name.clone()];
        if old.kind != new.kind || !is_same_name(name, &self.after.0[new.name.clone()]) {
            return Err(fault);
        }
        let texts = (
            &self.before.0[old.start..old.end],
            &self.after.0[new.start..new.end],
        );
        match old.kind {
            NodeKind::Text if space == Space::Styled => {
                let old = trimmed(self.before.0, old.start..old.end);
                let new = trimmed(self.after.0, new.start..new.end);
                let is_same = self.before.0[old] == self.after.0[new];
                is_same.then_some(()).ok_or(fault)
            }
            NodeKind::Text if space == Space::Joined => {
                let old_words = words(self.before.0, old.start..old.end);
                let new_words = words(self.after.0, new.start..new.end);
                let is_same = old_words
                    .map(|word| &self.before.0[word])
                    .eq(new_words.map(|word| &self.after.0[word]));
                is_same.then_some(()).ok_or(fault)
            }
            NodeKind::Text | NodeKind::Comment | NodeKind::Declaration => {
                (texts.0 == texts.1).then_some(()).ok_or(fault)
            }
            NodeKind::Expression => {
                self.code(old.inner.clone(), new.inner.clone(), Form::Expression)
            }
            NodeKind::Tag => {
                let form = match name {
                    b"const" => Form::Declarator,
                    b"debug" => Form::Expressions,
                    _ => Form::Expression,
                };
                self.code(old.inner.clone(), new.inner.clone(), form)
            }
            NodeKind::Element => {
                let is_kept = old.is_raw == new.is_raw && old.is_closed == new.is_closed;
                let is_code = old.parent == 0 && matches!(name, b"script" | b"style");
                let is_same_text = !old.is_raw
                    || is_code
                    || self.before.0[old.inner.clone()] == self.after.0[new.inner.clone()];
                if !(is_kept || old.is_void) || !is_same_text {
                    return Err(fault);
                }
                self.attributes(old, new)?;
                let inner = space_in(self.before.0, self.before.1, &self.keeping_names, old_id);
                self.children(old_id, new_id, space.max(inner))
            }
            NodeKind::Block | NodeKind::Root => self.children(old_id, new_id, space),
            NodeKind::Branch => {
                self.head(name, old.inner.clone(), new.inner.clone())?;
                self.children(old_id, new_id, space)
            }
        }
    }

    fn code(
        &mut self,
        old: Range<usize>,
        new: Range<usize>,
        form: Form,
    ) -> Result<(), Unformattable> {
        let old = trimmed(self.before.0, old);
        let new = trimmed(self.after.0, new);
        let form = match &self.before.0[old.clone()] {
            text if text.starts_with(b"const ") || text.starts_with(b"let ") => Form::Declaration,
            _ => form,
        };
        self.fragments
            .compare((self.before.0, old), (self.after.0, new), form)
    }

    fn head(
        &mut self,
        name: &[u8],
        old: Range<usize>,
        new: Range<usize>,
    ) -> Result<(), Unformattable> {
        let form = match name {
            b"snippet" => Form::Snippet,
            b"then" | b"catch" => Form::Pattern,
            b"each" => {
                let old_head = EachHead::read(self.before.0, old.clone());
                let new_head = EachHead::read(self.after.0, new);
                self.code(old_head.list, new_head.list, Form::Expression)?;
                let pairs = [
                    (old_head.item, new_head.item, Form::Pattern),
                    (old_head.index, new_head.index, Form::Pattern),
                    (old_head.key, new_head.key, Form::Expression),
                ];
                for pair in pairs {
                    match pair {
                        (Some(old), Some(new), form) => self.code(old, new, form)?,
                        (None, None, _) => {}
                        _ => return Err(changed(old.start)),
                    }
                }
                return Ok(());
            }
            b"await" => {
                let word_in = |source, range: &Range<usize>| {
                    [&b"then"[..], b"catch"]
                        .into_iter()
                        .find_map(|word| find_word(source, range.clone(), word))
                };
                let words = (word_in(self.before.0, &old), word_in(self.after.0, &new));
                if let (Some(old_word), Some(new_word)) = words {
                    self.code(
                        old.start..old_word.start,
                        new.start..new_word.start,
                        Form::Expression,
                    )?;
                    let is_same = self.before.0[old_word.clone()] == self.after.0[new_word.clone()];
                    is_same.then_some(()).ok_or(changed(old.start))?;
                    return self.code(old_word.end..old.end, new_word.end..new.end, Form::Pattern);
                }
                Form::Expression
            }
            _ => Form::Expression,
        };
        self.code(old, new, form)
    }

    fn attributes(&mut self, old: &Node, new: &Node) -> Result<(), Unformattable> {
        let olds = self.before.1.attributes_of(old);
        let news = self.after.1.attributes_of(new);
        if olds.len() != news.len() {
            return Err(changed(old.start));
        }
        olds.iter()
            .zip(news)
            .try_for_each(|(old, new)| self.attribute(old, new))
    }

    fn attribute(&mut self, old: &Attribute, new: &Attribute) -> Result<(), Unformattable> {
        let fault = changed(old.start);
        if old.kind == AttributeKind::Comment || new.kind == AttributeKind::Comment {
            let old_text = self.before.0[old.start..old.end].trim_ascii_end();
            let new_text = self.after.0[new.start..new.end].trim_ascii_end();
            return (old.kind == new.kind && old_text == new_text)
                .then_some(())
                .ok_or(fault);
        }
        let (old_value, new_value) = (value_of(self.before, old), value_of(self.after, new));
        if old_value.name != new_value.name {
            return Err(fault);
        }
        let pieces = old_value.pieces.iter().zip(&new_value.pieces);
        if old_value.pieces.len() != new_value.pieces.len() {
            return Err(fault);
        }
        for (old_piece, new_piece) in pieces {
            match (old_piece, new_piece) {
                (Piece::Code(old), Piece::Code(new)) => {
                    self.code(old.clone(), new.clone(), Form::Expressions)?;
                }
                (Piece::Text(old), Piece::Text(new)) => {
                    let texts = (&self.before.0[old.clone()], &self.after.0[new.clone()]);
                    let is_same = if old_value.name == b"class" {
                        let words = words(self.before.0, old.clone()).map(|w| &self.before.0[w]);
                        let is_joined =
                            |text: &[u8]| (space_before(text) > 0, space_after(text) > 0);
                        let is_last = old.end == old_value.end;
                        let (old_ends, new_ends) = (is_joined(texts.0), is_joined(texts.1));
                        words.eq(super::text::words(self.after.0, new.clone())
                            .map(|word| &self.after.0[word]))
                            && old_ends.0 == new_ends.0
                            && (is_last || old_ends.1 == new_ends.1)
                    } else {
                        texts.0 == texts.1
                    };
                    is_same.then_some(()).ok_or(fault)?;
                }
                _ => return Err(fault),
            }
        }
        Ok(())
    }
}

enum Piece {
    Code(Range<usize>),
    Text(Range<usize>),
}

struct Value<'a> {
    name: &'a [u8],
    pieces: Vec<Piece>,
    end: usize,
}

/// The name and value of an attribute, however short it is written.
fn value_of<'a>((source, markup): File<'a>, attribute: &Attribute) -> Value<'a> {
    let mut pieces = Vec::new();
    if attribute.kind == AttributeKind::Braced {
        let inner = trimmed(source, attribute.start + 1..attribute.end - 1);
        let code = &source[inner.clone()];
        let marks = [&b"..."[..], b"@attach"];
        let mark = marks.into_iter().find(|mark| code.starts_with(mark));
        let start = inner.start + mark.map_or(0, <[u8]>::len);
        pieces.push(Piece::Code(start..inner.end));
        return Value {
            name: mark.unwrap_or(code),
            pieces,
            end: inner.end,
        };
    }
    let name = &source[attribute.name.clone()];
    let Some(value) = attribute.value.clone() else {
        if let Some(colon) = memchr::memchr(b':', name)
            && matches!(&name[..colon], b"bind" | b"class" | b"let" | b"style")
        {
            let start = attribute.name.start + colon + 1;
            let end = memchr::memchr(b'|', name)
                .map_or(attribute.name.end, |bar| attribute.name.start + bar);
            pieces.push(Piece::Code(start..end));
        }
        return Value {
            name,
            pieces,
            end: attribute.end,
        };
    };
    let mut at = value.start;
    for expression in &markup.expressions[attribute.expressions.clone()] {
        if at < expression.start {
            pieces.push(Piece::Text(at..expression.start));
        }
        pieces.push(Piece::Code(expression.start + 1..expression.end - 1));
        at = expression.end;
    }
    if at < value.end {
        pieces.push(Piece::Text(at..value.end));
    }
    Value {
        name,
        pieces,
        end: value.end,
    }
}

/// The nodes in another one that aren't space, and whether there is space at the end.
fn items((source, markup): File, parent: u32) -> (Vec<Item>, bool) {
    let mut items = Vec::new();
    let mut has_space = false;
    for id in markup.children(parent) {
        let node = &markup.nodes[id as usize];
        let text = &source[node.start..node.end];
        let is_text = node.kind == NodeKind::Text;
        if is_text && is_blank(text) {
            has_space = true;
            continue;
        }
        items.push(Item {
            id,
            has_space: has_space || is_text && space_before(text) > 0,
        });
        has_space = is_text && space_after(text) > 0;
    }
    (items, has_space)
}

/// The space between the nodes in another one, as it is.
fn raw_blanks<'a>((source, markup): File<'a>, parent: u32) -> Vec<&'a [u8]> {
    let nodes = markup.children(parent).map(|id| &markup.nodes[id as usize]);
    nodes
        .filter(|node| node.kind == NodeKind::Text)
        .map(|node| &source[node.start..node.end])
        .collect()
}

/// The names of branches may have any space between their words.
fn is_same_name(old: &[u8], new: &[u8]) -> bool {
    old == new || old.starts_with(b"else") && new == b"else if" && old.ends_with(b"if")
}
