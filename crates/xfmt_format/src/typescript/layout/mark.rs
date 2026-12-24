use super::doc::{Doc, ENCLOSING, Element, FLAT, FORCED, MODES, TARGET_FORCED, Tag};

/// A place in a document to return to.
#[derive(Debug)]
pub(crate) struct Mark {
    elements: usize,
    last: Option<Element>,
    scratch: usize,
    words: usize,
    open: usize,
    choices: usize,
    group: Option<Element>,
    width: u32,
    has_suffix: bool,
}

impl Doc {
    pub(crate) fn mark(&self) -> Mark {
        Mark {
            elements: self.elements.len(),
            last: self.elements.last().copied(),
            scratch: self.scratch.len(),
            words: self.words.len(),
            open: self.open.len(),
            choices: self.choices.len(),
            group: self.open.last().map(|&group| self.elements[group as usize]),
            width: self.width,
            has_suffix: self.has_suffix,
        }
    }

    /// Takes back everything that was added since the mark.
    pub(crate) fn reset(&mut self, mark: Mark) {
        self.elements.truncate(mark.elements);
        self.scratch.truncate(mark.scratch);
        self.words.truncate(mark.words);
        self.open.truncate(mark.open);
        self.choices.truncate(mark.choices);
        if let (Some(last), Some(kept)) = (self.elements.last_mut(), mark.last) {
            *last = kept;
        }
        if let (Some(&group), Some(kept)) = (self.open.last(), mark.group) {
            self.elements[group as usize] = kept;
        }
        self.width = mark.width;
        self.has_suffix = mark.has_suffix;
    }

    /// Takes away every place to break since the mark.
    pub(crate) fn flatten(&mut self, mark: &Mark) {
        if let (Some(&group), Some(kept)) = (self.open.last(), mark.group) {
            self.elements[group as usize].flags = kept.flags;
        }
        for element in &mut self.elements[mark.elements..] {
            element.flags &= !(FORCED | TARGET_FORCED);
            if element.tag == Tag::Only {
                let is_shown = element.value & FLAT != 0;
                element.value = if is_shown { MODES } else { 0 };
                element.a = ENCLOSING;
                continue;
            }
            let has_space = match element.tag {
                Tag::Line => false,
                Tag::Space | Tag::Hard => true,
                _ => continue,
            };
            self.words.push(if has_space { " " } else { "" });
            element.tag = Tag::Word;
            element.a = self.words.len() as u32 - 1;
        }
    }
}
