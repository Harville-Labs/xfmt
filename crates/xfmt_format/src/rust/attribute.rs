use super::{
    area::{Area, STEP, TooWide, Written},
    token::{Kind, MULTILINE},
    tree::{NONE, Node, Shape},
    writer::Writer,
};

/// The widest list of arguments that stays on one line in an attribute.
const ATTRIBUTE_WIDTH: usize = 70;

/// The widest line that a list of derived traits may end on.
const DERIVES_WIDTH: usize = 96;

impl Writer<'_> {
    /// Writes the attributes before some code and moves to where the code goes.
    pub(super) fn attributes(&mut self, first: u32, head: u32, margin: usize) -> Written {
        self.attribute_lines(first, head, margin)?;
        self.lead(head, margin, false);
        Ok(())
    }

    /// Writes the attribute of a parameter or tuple field on the line of what it belongs to.
    pub(super) fn attribute_beside(&mut self, node: Node, room: usize) -> bool {
        let is_unnamed = match node.shape {
            Shape::Parameter | Shape::GenericParameter => true,
            Shape::FieldDefinition => node.op == NONE,
            _ => false,
        };
        let (first, head) = (node.first, node.head);
        let is_lone = is_unnamed
            && !self.token(first).kind.is_doc()
            && self.attribute_end(first) == head
            && self.comments_within(first, head + 1) == 0;
        is_lone
            && self.attempt(|writer| {
                let start = writer.out.len();
                writer.attribute(first, head, 0)?;
                writer.put(b" ");
                let width = writer.columns(&writer.out[start..]) + writer.width(head, node.end);
                let fits = !writer.is_multiline(start) && width <= room;
                if fits { Ok(()) } else { Err(TooWide) }
            })
    }

    /// Writes each attribute or doc comment on its own line.
    pub(super) fn attribute_lines(&mut self, first: u32, end: u32, margin: usize) -> Written {
        let mut at = first;
        while at < end {
            if at > first {
                self.lead(at, margin, false);
            }
            let next = self.attribute_end(at);
            if self.token(at).kind.is_doc() {
                self.doc(at, margin);
                at = next;
                continue;
            }
            let last = self.derives_end(at, end);
            let has_derives = last > next || self.is_derive(at);
            if has_derives && self.attempt(|writer| writer.derives(at, last, margin)) {
                at = last;
                continue;
            }
            let is_plain = self.comments_within(at, next) == 0
                && self.attempt(|writer| writer.attribute(at, next, margin));
            if !is_plain {
                self.verbatim(at, next);
            }
            at = next;
        }
        Ok(())
    }

    /// Finds the token after the attribute or doc comment that starts here.
    pub(super) fn attribute_end(&self, at: u32) -> u32 {
        if self.token(at).kind.is_doc() {
            return at + 1;
        }
        let mut depth = 0;
        let mut at = at;
        loop {
            let kind = self.token(at).kind;
            at += 1;
            if kind.is_open() {
                depth += 1;
            } else if kind.is_close() {
                depth -= 1;
                if depth == 0 {
                    return at;
                }
            } else if kind == Kind::End {
                return at - 1;
            }
        }
    }

    fn doc(&mut self, at: u32, margin: usize) {
        let token = self.token(at);
        let text = token.text(self.source);
        if token.has(MULTILINE) {
            self.comment_text(text, margin);
            return;
        }
        let trimmed = text.trim_ascii_end();
        let keeps = text.ends_with(b"  ") && !text[trimmed.len()..].contains(&b'\r');
        self.put(if keeps { text } else { trimmed });
    }

    /// Whether an attribute says to leave the code alone.
    pub(super) fn is_skipped(&self, first: u32, head: u32) -> bool {
        (first..head).any(|at| match self.text(at) {
            b"rustfmt_skip" => true,
            b"rustfmt" => {
                self.token(at + 1).kind == Kind::PathSep
                    && self.text(at + 2) == b"skip"
                    && self.token(at + 3).kind != Kind::PathSep
            }
            _ => false,
        })
    }

    fn is_derive(&self, at: u32) -> bool {
        self.token(at).kind == Kind::Pound
            && self.token(at + 1).kind == Kind::OpenBracket
            && self.text(at + 2) == b"derive"
            && self.token(at + 3).kind == Kind::OpenParen
    }

    /// Finds the end of the run of `derive` attributes that starts here.
    fn derives_end(&self, at: u32, end: u32) -> u32 {
        let mut last = at;
        while last < end && self.is_derive(last) {
            let is_apart =
                last > at && (self.token(last).lines > 1 || !self.comments_before(last).is_empty());
            if is_apart {
                break;
            }
            last = self.attribute_end(last);
        }
        last
    }

    /// Writes several `derive` attributes as one.
    fn derives(&mut self, first: u32, end: u32, margin: usize) -> Written {
        if self.comments_within(first, end) > 0 {
            return Err(TooWide);
        }
        let mut names = Vec::new();
        let mut at = first;
        while at < end {
            let close = self.attribute_end(at) - 2;
            let mut start = at + 4;
            for next in at + 4..=close {
                let kind = self.token(next).kind;
                if next == close || kind == Kind::Comma {
                    if next > start {
                        names.push((start, next));
                    }
                    start = next + 1;
                } else if !matches!(
                    kind,
                    Kind::Name | Kind::PathSep | Kind::Crate | Kind::SelfValue | Kind::Super
                ) {
                    return Err(TooWide);
                }
            }
            at = close + 2;
        }
        let start = self.point();
        self.put(b"#[derive(");
        self.names(&names, b", ");
        let width = self.columns(&self.out[start.at..]) + 2;
        if width + margin <= DERIVES_WIDTH {
            self.put(b")]");
            return Ok(());
        }
        self.back(start);
        self.put(b"#[derive(");
        self.new_line(margin + STEP);
        let from = self.out.len();
        self.names(&names, b", ");
        let is_wide = self.columns(&self.out[from..]) + margin + STEP > super::area::MAX_WIDTH;
        if is_wide {
            self.out.truncate(from);
            for (index, &(start, end)) in names.iter().enumerate() {
                if index > 0 {
                    self.new_line(margin + STEP);
                }
                self.names(&[(start, end)], b"");
                self.put(b",");
            }
        } else {
            self.put(b",");
        }
        self.new_line(margin);
        self.put(b")]");
        Ok(())
    }

    fn names(&mut self, names: &[(u32, u32)], separator: &[u8]) {
        for (index, &(start, end)) in names.iter().enumerate() {
            if index > 0 {
                self.put(separator);
            }
            for at in start..end {
                self.put(self.text(at));
            }
        }
    }

    fn attribute(&mut self, first: u32, end: u32, margin: usize) -> Written {
        let open = if self.token(first + 1).kind == Kind::Not {
            first + 2
        } else {
            first + 1
        };
        for at in first..=open {
            self.put(self.text(at));
        }
        let area = Area::line(margin).after((open - first) as usize + 1)?;
        let next = self.meta(open + 1, end - 1, area)?;
        if next != end - 1 {
            return Err(TooWide);
        }
        self.put(b"]");
        Ok(())
    }

    /// Writes `path`, `path = value` or `path(list)`, and returns the token after it.
    fn meta(&mut self, first: u32, end: u32, area: Area) -> Written<u32> {
        let start = self.out.len();
        let mut at = first;
        if at < end && self.token(at).kind == Kind::PathSep {
            self.put(b"::");
            at += 1;
        }
        loop {
            let kind = self.token(at).kind;
            if at >= end || kind != Kind::Name && !kind.is_keyword() {
                return Err(TooWide);
            }
            self.put(self.text(at));
            at += 1;
            if at >= end || self.token(at).kind != Kind::PathSep {
                break;
            }
            self.put(b"::");
            at += 1;
        }
        if at >= end {
            return Ok(at);
        }
        match self.token(at).kind {
            Kind::Eq => {
                if !self.is_literal(at + 1) {
                    return Err(TooWide);
                }
                self.put(b" = ");
                self.token_text(at + 1);
                Ok(at + 2)
            }
            Kind::OpenParen => self.meta_list(at, end, start, area),
            _ => Ok(at),
        }
    }

    fn is_literal(&self, at: u32) -> bool {
        matches!(
            self.token(at).kind,
            Kind::Text | Kind::Number | Kind::Character | Kind::Boolean
        )
    }

    /// Writes one argument of an attribute and returns the token after it.
    fn meta_item(&mut self, at: u32, end: u32, area: Area) -> Written<u32> {
        if self.is_literal(at) {
            self.token_text(at);
            return Ok(at + 1);
        }
        self.meta(at, end, area)
    }

    /// Writes `(a, b)` after a name that starts at `from`.
    fn meta_list(&mut self, open: u32, end: u32, from: usize, area: Area) -> Written<u32> {
        let area = area.before(1)?;
        let mut items = Vec::new();
        let mut at = open + 1;
        let mut has_comma = false;
        while at < end && self.token(at).kind != Kind::CloseParen {
            items.push(at);
            let start = self.point();
            at = self.meta_item(at, end, Area::line(0))?;
            self.back(start);
            has_comma = self.token(at).kind == Kind::Comma;
            if has_comma {
                at += 1;
            } else if self.token(at).kind != Kind::CloseParen {
                return Err(TooWide);
            }
        }
        if at >= end {
            return Err(TooWide);
        }
        let close = at;
        has_comma &= close + 1 != end;
        let used = self.last_width(from);
        let row = area.width.saturating_sub(used + 2);
        self.put(b"(");
        let content = self.point();
        let written = self.meta_row(&items, end, area.after(used + 1));
        let width = self.columns(&self.out[content.at..]);
        let limit = if items.len() == 1 {
            row
        } else {
            row.min(ATTRIBUTE_WIDTH)
        };
        let fits = if self.is_multiline(content.at) {
            items.len() == 1 && self.first_width(content.at) <= row
        } else {
            width <= limit
        };
        if written.is_err() || !fits {
            self.back(content);
            let nested = area.block().nested().before(1)?;
            for (index, &item) in items.iter().enumerate() {
                self.new_line(nested.margin());
                self.meta_item(item, end, nested)?;
                if index + 1 < items.len() || has_comma {
                    self.put(b",");
                }
            }
            self.new_line(area.indent);
        } else if has_comma {
            self.put(b",");
        }
        self.put(b")");
        Ok(close + 1)
    }

    fn meta_row(&mut self, items: &[u32], end: u32, area: Written<Area>) -> Written {
        let area = area?;
        for (index, &item) in items.iter().enumerate() {
            if index > 0 {
                self.put(b", ");
            }
            self.meta_item(item, end, area)?;
        }
        Ok(())
    }
}
