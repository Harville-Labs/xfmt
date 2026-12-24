use std::ops::Range;

use memchr::memchr;
use xfmt_syntax::{Attribute, Markup, NodeKind};

use super::{
    super::{
        space::{inline_names, keeping_names},
        text::{trimmed, words},
    },
    attribute::{Loop, Role, declarations, is_escaped},
    facts::{Facts, Names, breaks_between, facts},
};
use crate::{
    Style, Unformattable, css,
    typescript::{Form, Fragments},
};

struct File<'a> {
    source: &'a [u8],
    markup: Markup,
    facts: Vec<Facts>,
}

impl<'a> File<'a> {
    fn new(source: &'a [u8], markup: &Markup) -> Self {
        let (keeping, inline) = (keeping_names(source, markup), inline_names(source, markup));
        let names = Names {
            keeping: &keeping,
            inline: &inline,
        };
        let mut markup = markup.clone();
        let facts = facts(source, &mut markup, &names);
        Self {
            source,
            markup,
            facts,
        }
    }

    /// What the compiler makes of the space before a node.
    fn space_before(&self, id: u32) -> Gap {
        let (fact, node) = (&self.facts[id as usize], &self.markup.nodes[id as usize]);
        let has_text = |id: u32| {
            let kind = self.markup.nodes[id as usize].kind;
            matches!(kind, NodeKind::Text | NodeKind::Expression)
        };
        match fact.previous {
            _ if !fact.shows_before => Gap::Free,
            _ if !fact.has_space_before => Gap::Nothing,
            Some(previous) if !has_text(id) && !has_text(previous) => {
                let end = self.markup.nodes[previous as usize].end;
                let is_dropped = breaks_between(self.source, end, node.start) > 0
                    || node.kind == NodeKind::Comment
                    || self.markup.nodes[previous as usize].kind == NodeKind::Comment;
                if is_dropped { Gap::Nothing } else { Gap::Space }
            }
            None if !has_text(id) => Gap::Nothing,
            _ => Gap::Space,
        }
    }

    fn space_after(&self, id: u32) -> Gap {
        let fact = &self.facts[id as usize];
        let has_text = self.markup.nodes[id as usize].kind == NodeKind::Text;
        match (fact.shows_after, fact.has_space_after && has_text) {
            (false, _) => Gap::Free,
            (true, false) => Gap::Nothing,
            (true, true) => Gap::Space,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gap {
    /// Space there doesn't show.
    Free,
    Nothing,
    Space,
}

struct Check<'a, 'b> {
    old: File<'a>,
    new: File<'a>,
    fragments: &'b mut Fragments,
    sheet: &'b mut css::Document,
    style: Style,
}

fn changed(offset: usize) -> Unformattable {
    Unformattable {
        offset,
        reason: "formatting would change what this markup means",
    }
}

/// Checks that the output has the same markup as the source, and shows the same on a page.
pub(in super::super) fn same_meaning(
    before: (&[u8], &Markup),
    after: (&[u8], &Markup),
    fragments: &mut Fragments,
    sheet: &mut css::Document,
    style: Style,
) -> Result<(), Unformattable> {
    let mut check = Check {
        old: File::new(before.0, before.1),
        new: File::new(after.0, after.1),
        fragments,
        sheet,
        style,
    };
    check.children(0, 0)
}

impl Check<'_, '_> {
    fn children(&mut self, old: u32, new: u32) -> Result<(), Unformattable> {
        let olds = self.old.facts[old as usize].children.clone();
        let news = self.new.facts[new as usize].children.clone();
        if olds.len() != news.len() {
            return Err(changed(self.old.markup.nodes[old as usize].start));
        }
        for (&old, &new) in olds.iter().zip(&news) {
            let is_same = self.old.space_before(old) == self.new.space_before(new)
                && (self.old.facts[old as usize].next.is_some()
                    || self.old.space_after(old) == self.new.space_after(new));
            if !is_same {
                return Err(changed(self.old.markup.nodes[old as usize].start));
            }
            self.node(old, new)?;
        }
        Ok(())
    }

    fn node(&mut self, old_id: u32, new_id: u32) -> Result<(), Unformattable> {
        let old = self.old.markup.nodes[old_id as usize].clone();
        let new = self.new.markup.nodes[new_id as usize].clone();
        let (before, after) = (self.old.source, self.new.source);
        let same = |is_same: bool| is_same.then_some(()).ok_or(changed(old.start));
        same(old.kind == new.kind)?;
        match old.kind {
            NodeKind::Text => {
                let old_words = words(before, old.start..old.end).map(|word| &before[word]);
                let new_words = words(after, new.start..new.end).map(|word| &after[word]);
                same(old_words.eq(new_words))
            }
            NodeKind::Expression => self.code(old.inner, new.inner, Form::Action),
            NodeKind::Element => {
                same(before[old.name.clone()] == after[new.name.clone()])?;
                same(old.is_closed == new.is_closed || old.is_void && new.is_void)?;
                let is_code =
                    old.parent == 0 && matches!(&before[old.name.clone()], b"script" | b"style");
                let is_kept = self.old.facts[old_id as usize].is_kept;
                same(is_kept == self.new.facts[new_id as usize].is_kept)?;
                let inners = (&before[old.inner.clone()], &after[new.inner.clone()]);
                same(!is_kept || is_code || inners.0 == inners.1)?;
                let olds = self.old.markup.attributes_of(&old).to_vec();
                let news = self.new.markup.attributes_of(&new).to_vec();
                same(olds.len() == news.len())?;
                for (old_attribute, new_attribute) in olds.iter().zip(&news) {
                    let name = &before[old.name.clone()];
                    self.attribute(old_attribute, new_attribute, name, old.parent == 0)?;
                }
                self.children(old_id, new_id)
            }
            _ => same(before[old.start..old.end] == after[new.start..new.end]),
        }
    }

    fn code(
        &mut self,
        old: Range<usize>,
        new: Range<usize>,
        form: Form,
    ) -> Result<(), Unformattable> {
        let old = trimmed(self.old.source, old);
        let new = trimmed(self.new.source, new);
        self.fragments
            .compare((self.old.source, old), (self.new.source, new), form)
    }

    fn attribute(
        &mut self,
        old: &Attribute,
        new: &Attribute,
        element: &[u8],
        is_root: bool,
    ) -> Result<(), Unformattable> {
        let (before, after) = (self.old.source, self.new.source);
        let fault = changed(old.start);
        let name = &before[old.name.clone()];
        if *name != after[new.name.clone()] {
            return Err(fault);
        }
        let (old, new) = match (old.value.clone(), new.value.clone()) {
            (None, None) => return Ok(()),
            (Some(old), Some(new)) => (old, new),
            _ => return Err(fault),
        };
        let texts = (&before[old.clone()], &after[new.clone()]);
        if texts.0 == texts.1 {
            return Ok(());
        }
        if is_escaped(texts.0) || is_escaped(texts.1) || memchr(b'"', texts.1).is_some() {
            return Err(fault);
        }
        let is_same = match Role::of(name, texts.0, element, is_root) {
            Role::Text => false,
            Role::Classes => {
                let old_words = words(before, old).map(|word| &before[word]);
                old_words.eq(words(after, new).map(|word| &after[word]))
            }
            Role::Style => {
                let old = declarations(self.sheet, texts.0, self.style);
                old.is_some() && old == declarations(self.sheet, texts.1, self.style)
            }
            Role::Loop => {
                let heads = (Loop::read(before, old), Loop::read(after, new));
                let (Some(old), Some(new)) = heads else {
                    return Err(fault);
                };
                self.code(old.names, new.names, Form::Parameters)?;
                self.code(old.list, new.list, Form::Action)?;
                before[old.word] == after[new.word]
            }
            Role::Handler => {
                self.code(old.clone(), new.clone(), Form::Action)
                    .or_else(|_| self.code(old, new, Form::Statements))?;
                true
            }
            Role::Code(form) => {
                self.code(old, new, form)?;
                true
            }
        };
        is_same.then_some(()).ok_or(fault)
    }
}
