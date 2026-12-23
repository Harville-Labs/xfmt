use super::{Blank, Printer};
use crate::go::{
    token::Kind,
    tree::{At, Id, List, Node},
};

impl Printer<'_> {
    /// Writes a statement. `ends_block` says whether a brace follows it.
    pub(super) fn statement(&mut self, id: Id, ends_block: bool) {
        if self.is_over() {
            return;
        }
        let first = self.tree.first(id);
        self.place(first);
        match self.tree.node(id) {
            Node::Declaration(group) => self.group(group),
            Node::Labeled { colon, statement } => {
                self.labeled(first, colon, statement, ends_block);
            }
            Node::Expression(value) => self.expression(value),
            Node::Send {
                channel,
                arrow,
                value,
            } => {
                self.expression(channel);
                self.space();
                self.placed(arrow);
                self.space();
                self.expression(value);
            }
            Node::Step { target, operator } => {
                self.value(target, 2);
                self.placed(operator);
            }
            Node::Assign {
                left,
                operator,
                right,
            } => self.assignment(first, left, operator, right),
            Node::Go(call) | Node::Defer(call) => {
                self.token(first);
                self.space();
                self.expression(call);
            }
            Node::Return(values) => self.return_(first, values),
            Node::Branch(label) => {
                self.token(first);
                if let Some(label) = label {
                    self.space();
                    self.placed(label);
                }
            }
            Node::Block(_) => self.block(id, true),
            _ => self.compound(id, ends_block),
        }
    }

    fn compound(&mut self, id: Id, ends_block: bool) {
        let first = self.tree.first(id);
        match self.tree.node(id) {
            Node::If {
                setup,
                condition,
                body,
                otherwise,
            } => {
                self.token(first);
                self.header(setup, Some(condition), None);
                self.block(body, true);
                if let Some(otherwise) = otherwise {
                    self.space();
                    self.symbol(Kind::Else, "else");
                    self.space();
                    self.statement(otherwise, ends_block);
                }
            }
            Node::Case {
                values,
                colon,
                body,
            } => {
                self.token(first);
                if !values.is_empty() {
                    self.space();
                    self.open_list(values, self.line_of(first), self.line_of(colon), 1);
                }
                self.placed(colon);
                self.statements(body, true, ends_block);
            }
            Node::Communication {
                statement,
                colon,
                body,
            } => {
                self.token(first);
                if let Some(statement) = statement {
                    self.space();
                    self.statement(statement, false);
                }
                self.placed(colon);
                self.statements(body, true, ends_block);
            }
            Node::Switch { setup, tag, body } => {
                self.token(first);
                self.header(setup, tag, None);
                self.block(body, false);
            }
            Node::TypeSwitch { setup, guard, body } => {
                self.token(first);
                if let Some(setup) = setup {
                    self.space();
                    self.statement(setup, false);
                    self.symbol(Kind::Semicolon, ";");
                }
                self.space();
                self.statement(guard, false);
                self.space();
                self.block(body, false);
            }
            Node::Select(body) => self.select(first, body),
            Node::For {
                setup,
                condition,
                step,
                body,
            } => {
                self.token(first);
                self.header(setup, condition, Some(step));
                self.block(body, true);
            }
            Node::Range {
                key,
                value,
                operator,
                subject,
                body,
            } => {
                self.token(first);
                self.space();
                if let (Some(key), Some(operator)) = (key, operator) {
                    self.range_names(key, value, operator);
                }
                self.symbol(Kind::Range, "range");
                self.space();
                self.expression(self.tree.without_parentheses(subject));
                self.space();
                self.block(body, true);
            }
            _ => {}
        }
    }

    fn range_names(&mut self, key: Id, value: Option<Id>, operator: At) {
        self.expression(key);
        if let Some(value) = value {
            self.place(self.tree.first(value));
            self.comma();
            self.space();
            self.expression(value);
        }
        self.space();
        self.placed(operator);
        self.space();
    }

    fn select(&mut self, first: At, body: Id) {
        self.token(first);
        self.space();
        let (open, close) = (self.tree.first(body), self.tree.last(body));
        let is_empty = matches!(self.tree.node(body), Node::Block(list) if list.is_empty());
        if is_empty && !self.has_comment_before(self.position(close)) {
            self.placed(open);
            self.placed(close);
        } else {
            self.block(body, false);
        }
    }

    fn labeled(&mut self, label: At, colon: At, statement: Id, ends_block: bool) {
        self.blank(Blank::Unindent);
        self.placed(label);
        self.placed(colon);
        self.blank(Blank::Indent);
        let is_empty = matches!(self.tree.node(statement), Node::Empty { .. });
        if !is_empty {
            self.break_line(self.first_line(statement), 1, None, true);
        } else if !ends_block {
            self.blank(Blank::Line);
            self.place(self.tree.first(statement));
            self.symbol(Kind::Semicolon, ";");
            return;
        }
        self.statement(statement, ends_block);
    }

    fn assignment(&mut self, first: At, left: List, operator: At, right: List) {
        let depth = if left.len() > 1 && right.len() > 1 {
            2
        } else {
            1
        };
        let line = self.line_of(operator);
        self.open_list(left, self.line_of(first), line, depth);
        self.space();
        self.placed(operator);
        self.space();
        self.open_list(right, line, 0, depth);
    }

    fn return_(&mut self, first: At, values: List) {
        self.token(first);
        if values.is_empty() {
            return;
        }
        self.space();
        if self.indents_all(values) {
            self.blank(Blank::Indent);
            self.loose_list(values, 1, false);
            self.blank(Blank::Unindent);
        } else {
            self.loose_list(values, 1, true);
        }
    }

    /// Writes what stands between a keyword and its body. Only a `for` has a step, which may be
    /// missing.
    fn header(&mut self, setup: Option<Id>, value: Option<Id>, step: Option<Option<Id>>) {
        self.space();
        let mut needs_space = value.is_some();
        let has_parts = setup.is_some() || step.flatten().is_some();
        if has_parts {
            if let Some(setup) = setup {
                self.statement(setup, false);
            }
            self.symbol(Kind::Semicolon, ";");
            self.space();
        }
        if let Some(value) = value {
            self.expression(self.tree.without_parentheses(value));
        }
        if has_parts && let Some(step) = step {
            self.symbol(Kind::Semicolon, ";");
            self.space();
            needs_space = step.is_some();
            if let Some(step) = step {
                self.statement(step, false);
            }
        }
        if needs_space {
            self.space();
        }
    }
}
