use memchr::memrchr;

use super::{
    area::{Area, STEP, TooWide, Written},
    overflow::Bracketed,
    pair::Between,
    parse::LIST_WIDTH,
    token::{Kind, MULTILINE},
    tree::{EXTRA, IN_MACRO, Id, PARSED, SPLIT, Shape},
    writer::Writer,
};

impl Writer<'_> {
    pub(super) fn macro_call(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let open = node.op;
        let close = node.end - 1;
        let start = self.point();
        self.flat(node.head, open);
        if !node.has(PARSED) {
            if self.token(open).kind == Kind::OpenBrace {
                self.put(b" ");
            }
            if self.is_empty_group(open, close) {
                self.put(self.text(open));
                self.put(self.text(close));
                return Ok(());
            }
            if !self.unparsed(open, close, area.margin()) {
                self.back(start);
                self.verbatim(node.head, node.end);
            }
            return Ok(());
        }
        if node.has(EXTRA) {
            self.put(self.text(open));
            for (index, &item) in self.kids(id).iter().enumerate() {
                let node = self.tree_node(item);
                self.lead(node.first, area.margin() + STEP, index == 0);
                if node.shape == Shape::Import {
                    self.verbatim(node.first, node.end);
                } else {
                    self.item(item, area.margin() + STEP);
                }
            }
            self.comments_in_lines(self.unwritten_comments(close), area.margin() + STEP, false);
            self.new_line(area.margin());
            self.put(self.text(close));
            return Ok(());
        }
        let is_vec = self.text(node.head) == b"vec" && open - node.head == 2;
        let is_vec = is_vec && !node.has(IN_MACRO);
        let kids = self.kids(id);
        if node.has(SPLIT) {
            self.back(start);
            let brackets: (&[u8], &[u8]) = if is_vec || self.token(open).kind == Kind::OpenBracket {
                (b"vec![", b"]")
            } else {
                (b"vec!(", b")")
            };
            let between = Between {
                open: brackets.0,
                infix: b"; ",
                close: brackets.1,
                leads: false,
            };
            return self.pair_of(id, &between, area);
        }
        let list = Bracketed {
            items: kids,
            open,
            close,
            from: start.at,
            limit: LIST_WIDTH,
            trailing: if is_vec {
                super::list::Trailing::InColumn
            } else if node.has(super::tree::TRAILING) {
                super::list::Trailing::Always
            } else {
                super::list::Trailing::Never
            },
            message: self.message_index(node),
            is_code: true,
            brackets: is_vec.then_some((b"[", b"]")),
        };
        self.bracketed(list, area)
    }

    fn is_empty_group(&self, open: u32, close: u32) -> bool {
        close == open + 1 && !self.has_comments(open, close)
    }

    /// Writes a bracket and what it holds moved left or right. Returns `false` when it is better
    /// left where it is.
    fn unparsed(&mut self, open: u32, close: u32, margin: usize) -> bool {
        let first = self.token(open).start as usize;
        let end = self.token(close).end as usize;
        let text = &self.source[first..end];
        let line = memrchr(b'\n', text).map_or(0, |at| at + 1);
        let closes_alone = text[line..]
            .iter()
            .all(|byte| matches!(byte, b' ' | b'\t' | b')' | b']' | b'}'));
        if self.token(open).kind != Kind::OpenBrace && (line == 0 || !closes_alone) {
            return false;
        }
        self.moved(open, close, margin);
        true
    }

    fn moved(&mut self, open: u32, close: u32, margin: usize) {
        let first = self.token(open).start as usize;
        let end = self.token(close).end as usize;
        let strings: Vec<_> = (open..close)
            .map(|at| self.token(at))
            .filter(|token| token.kind == Kind::Text && token.has(MULTILINE))
            .map(|token| (token.start as usize - first, token.end as usize - first))
            .collect();
        self.moved_lines(&self.source[first..end], &strings, margin);
        self.commented += self.comments_within(open, close + 1);
    }

    pub(super) fn macro_rules(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        let _ = indent;
        if node.end <= node.head {
            return Err(TooWide);
        }
        self.verbatim(node.head, node.end);
        Ok(())
    }
}
