use super::{Blank, Printer};
use crate::go::{
    token::Kind,
    tree::{Id, List, Node},
};

/// The longest function on one line.
const SHORT: u32 = 100;

impl Printer<'_> {
    pub(super) fn block(&mut self, id: Id, is_indented: bool) {
        let Node::Block(statements) = self.tree.node(id) else {
            return;
        };
        let last = self.tree.last(id);
        self.placed(self.tree.first(id));
        self.statements(statements, is_indented, true);
        self.break_line(self.line_of(last), 1, None, true);
        self.placed(last);
    }

    /// Writes statements on lines of their own. The branches of a `switch` aren't indented, and
    /// each starts a new section.
    pub(super) fn statements(&mut self, list: List, is_indented: bool, ends_block: bool) {
        if is_indented {
            self.blank(Blank::Indent);
        }
        let items = self.items(list);
        let slot = self.open_slot();
        let mut labels = 0;
        let mut count = 0;
        for &statement in items {
            if self.is_over() {
                break;
            }
            if matches!(self.tree.node(statement), Node::Empty { .. }) {
                continue;
            }
            let started = self.buffers.starts[slot] + labels;
            let is_section = count == 0 || !is_indented || self.state.line > started;
            self.break_line(self.first_line(statement), 1, None, is_section);
            self.state.start = Some(slot);
            self.statement(statement, ends_block && count == items.len() - 1);
            labels = self.count_labels(statement);
            count += 1;
        }
        self.close_slot();
        if is_indented {
            self.blank(Blank::Unindent);
        }
    }

    fn count_labels(&self, mut id: Id) -> u32 {
        let mut count = 0;
        while let Node::Labeled { statement, .. } = self.tree.node(id) {
            count += 1;
            id = statement;
        }
        count
    }

    /// Writes the body of a function, on the line of its head if both are short.
    pub(super) fn function_body(&mut self, head: u32, blank: Blank, body: Id) {
        let Node::Block(statements) = self.tree.node(body) else {
            return;
        };
        let level = std::mem::replace(&mut self.state.level, 0);
        if head <= SHORT && head + self.body_size(body, statements, SHORT) <= SHORT {
            self.short_body(blank, body, statements);
        } else {
            self.space();
            self.block(body, true);
        }
        self.state.level = level;
    }

    fn short_body(&mut self, blank: Blank, body: Id, statements: List) {
        self.blank(blank);
        self.placed(self.tree.first(body));
        let items = self.items(statements);
        if !items.is_empty() {
            self.space();
            for (index, &statement) in items.iter().enumerate() {
                if index > 0 {
                    self.symbol(Kind::Semicolon, ";");
                    self.space();
                }
                self.statement(statement, index == items.len() - 1);
            }
            self.space();
        }
        self.state.keeps_break = !self.state.keeps_break;
        self.placed(self.tree.last(body));
        self.state.keeps_break = !self.state.keeps_break;
    }
}
