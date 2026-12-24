use xfmt_syntax::NodeKind;

use super::Page;

/// Lines can't break next to a tag where the space would show, so the mark at the end or start of
/// a tag moves to the line of its neighbor, as in `<b>a</b\n>`.
impl Page<'_, '_> {
    pub(super) fn is_text_like(&self, id: u32) -> bool {
        matches!(self.node(id).kind, NodeKind::Text | NodeKind::Comment)
    }

    pub(super) fn is_self_closing(&self, id: u32) -> bool {
        let node = self.node(id);
        node.kind == NodeKind::Element && (node.is_closed || node.is_void)
    }

    fn ends_with_text(&self, id: u32) -> bool {
        let mut at = id;
        while let Some(last) = self.last(at) {
            at = last;
        }
        self.is_text_like(at) || self.is(at, NodeKind::Expression)
    }

    /// `</p` + `>123`
    pub(super) fn takes_end_of_previous(&self, id: u32) -> bool {
        let fact = self.fact(id);
        fact.previous.is_some_and(|previous| {
            !self.is(previous, NodeKind::Declaration) && !self.is_text_like(previous)
        }) && fact.shows_before
            && !fact.has_space_before
    }

    /// `</a` + `></p`
    pub(super) fn takes_end_of_last_child(&self, id: u32) -> bool {
        self.last(id).is_some_and(|last| {
            let fact = self.fact(last);
            fact.shows_after && !fact.has_space_after && !self.ends_with_text(last)
        })
    }

    /// `123</p` + `>`
    pub(super) fn takes_start_of_closing_tag(&self, id: u32) -> bool {
        let fact = self.fact(id);
        fact.next.is_none() && !fact.has_space_after && fact.shows_after && self.ends_with_text(id)
    }

    /// `123<p` + `>`
    pub(super) fn takes_start_of_next(&self, id: u32) -> bool {
        let fact = self.fact(id);
        fact.next.is_some_and(|next| !self.is_text_like(next))
            && self.is_text_like(id)
            && fact.shows_after
            && !fact.has_space_after
    }

    /// `<p` + `>123`
    pub(super) fn takes_end_of_opening_tag(&self, id: u32) -> bool {
        let fact = self.fact(id);
        fact.previous.is_none() && fact.shows_before && !fact.has_space_before
    }

    /// Writes the `<p` or `{{` of a node.
    fn start_mark(&mut self, id: u32) {
        if self.is(id, NodeKind::Element) {
            let name = self.node(id).name.clone();
            self.word("<");
            self.copy(name);
        } else {
            self.word("{{");
        }
    }

    /// Writes the `>`, `/>` or `}}` of a node.
    fn end_mark(&mut self, id: u32) {
        let mark = match self.node(id).kind {
            NodeKind::Expression => "}}",
            _ if self.is_self_closing(id) => "/>",
            _ => ">",
        };
        self.word(mark);
    }

    /// Writes the marks of other tags that belong right before a node.
    pub(super) fn prefix(&mut self, id: u32) {
        if self.takes_end_of_opening_tag(id) {
            self.word(">");
        } else if self.takes_end_of_previous(id)
            && let Some(previous) = self.fact(id).previous
        {
            self.end_mark(previous);
        }
    }

    /// Writes the marks of other tags that belong right after a node.
    pub(super) fn suffix(&mut self, id: u32) {
        if self.takes_start_of_closing_tag(id) {
            let name = self.node(self.node(id).parent).name.clone();
            self.word("</");
            self.copy(name);
        } else if self.takes_start_of_next(id)
            && let Some(next) = self.fact(id).next
        {
            self.start_mark(next);
        }
    }

    pub(super) fn opening_start(&mut self, id: u32) {
        let previous = self.fact(id).previous;
        if previous.is_none_or(|previous| !self.takes_start_of_next(previous)) {
            self.prefix(id);
            self.start_mark(id);
        }
    }

    pub(super) fn opening_end(&mut self, id: u32) {
        let first = self.first(id);
        if first.is_none_or(|first| !self.takes_end_of_opening_tag(first)) {
            self.word(">");
        }
    }

    pub(super) fn closing_tag(&mut self, id: u32) {
        let last = self.last(id);
        let is_open = !self.is_self_closing(id);
        if is_open && last.is_none_or(|last| !self.takes_start_of_closing_tag(last)) {
            if self.takes_end_of_last_child(id)
                && let Some(last) = last
            {
                self.end_mark(last);
            }
            let name = self.node(id).name.clone();
            self.word("</");
            self.copy(name);
        }
        self.closing_end(id);
    }

    /// Whether the node after this one, or the parent, writes the mark at its end.
    pub(super) fn gives_end_away(&self, id: u32) -> bool {
        match self.fact(id).next {
            Some(next) => self.takes_end_of_previous(next),
            None => {
                let parent = self.node(id).parent;
                parent != 0 && self.takes_end_of_last_child(parent)
            }
        }
    }

    pub(super) fn closing_end(&mut self, id: u32) {
        if !self.gives_end_away(id) {
            self.end_mark(id);
            self.suffix(id);
        }
    }
}
