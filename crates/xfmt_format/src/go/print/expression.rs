use super::{Blank, Printer, list::Place};
use crate::go::{
    token::Kind,
    tree::{At, Id, List, Node},
};

impl Printer<'_> {
    pub(super) fn expression(&mut self, id: Id) {
        self.value(id, 1);
    }

    /// Writes a type or a value. A greater depth leaves out more spaces around operators.
    pub(super) fn value(&mut self, id: Id, depth: u32) {
        if self.is_over() {
            return;
        }
        let first = self.tree.first(id);
        let last = self.tree.last(id);
        self.place(first);
        match self.tree.node(id) {
            Node::Name => self.token(first),
            Node::Literal => self.literal(first),
            Node::Binary { .. } => self.binary(id, depth),
            Node::Pair { key, colon, value } => {
                self.expression(key);
                self.placed(colon);
                self.space();
                self.expression(value);
            }
            Node::Star(base) => {
                self.token(first);
                self.expression(base);
            }
            Node::Unary(value) => {
                self.token(first);
                self.value(value, depth);
            }
            Node::Function { signature, body } => {
                self.token(first);
                let start = self.state.column - "func".len() as u32;
                self.signature(signature);
                let size = self.distance(first, start);
                self.function_body(size, Blank::Space, body);
            }
            Node::Parentheses(inner) => {
                if matches!(self.tree.node(inner), Node::Parentheses(_)) {
                    self.value(inner, depth);
                } else {
                    self.token(first);
                    self.value(inner, depth.saturating_sub(1).max(1));
                    self.placed(last);
                }
            }
            Node::Selector { target, name } => {
                if self.selector(target, name, depth) {
                    self.blank(Blank::Unindent);
                }
            }
            Node::Call {
                function,
                open,
                arguments,
                ellipsis,
            } => {
                let depth = if arguments.len() > 1 {
                    depth + 1
                } else {
                    depth
                };
                let is_indented = self.callee(function, depth);
                self.arguments(arguments, open, ellipsis, last, depth);
                if is_indented {
                    self.blank(Blank::Unindent);
                }
            }
            Node::Composite { of, open, elements } => {
                if let Some(of) = of {
                    self.value(of, depth);
                }
                self.elements(open, elements, last);
            }
            _ => self.indexed(id, depth),
        }
    }

    fn indexed(&mut self, id: Id, depth: u32) {
        let last = self.tree.last(id);
        match self.tree.node(id) {
            Node::Assertion {
                target,
                open,
                asserted,
            } => {
                self.value(target, depth);
                self.symbol(Kind::Dot, ".");
                self.placed(open);
                match asserted {
                    Some(asserted) => self.expression(asserted),
                    None => self.symbol(Kind::Type, "type"),
                }
            }
            Node::Index {
                target,
                open,
                arguments,
            } => {
                self.value(target, 1);
                self.placed(open);
                if let &[index] = self.items(arguments) {
                    self.value(index, depth + 1);
                } else {
                    let (before, after) = (self.line_of(open), self.line_of(last));
                    self.enclosed(arguments, before, after, depth + 1);
                }
            }
            Node::Slice {
                target,
                open,
                low,
                high,
                max,
            } => {
                self.value(target, 1);
                self.placed(open);
                self.slice([low, high, max], depth);
            }
            _ => {
                self.type_(id);
                return;
            }
        }
        self.placed(last);
    }

    fn type_(&mut self, id: Id) {
        let first = self.tree.first(id);
        match self.tree.node(id) {
            Node::Ellipsis(of) => {
                self.token(first);
                if let Some(of) = of {
                    self.expression(of);
                }
            }
            Node::Array { length, element } => {
                self.token(first);
                if let Some(length) = length {
                    self.expression(length);
                }
                self.symbol(Kind::CloseBracket, "]");
                self.expression(element);
            }
            Node::Struct { open, fields } => {
                self.token(first);
                self.structure(open, fields, self.tree.last(id));
            }
            Node::Interface { open, fields } => {
                self.token(first);
                self.interface(open, fields, self.tree.last(id));
            }
            Node::Signature { .. } => {
                self.token(first);
                self.signature(id);
            }
            Node::Map { key, value } => {
                self.token(first);
                self.symbol(Kind::OpenBracket, "[");
                self.expression(key);
                self.symbol(Kind::CloseBracket, "]");
                self.expression(value);
            }
            Node::Channel {
                can_receive,
                arrow,
                value,
                ..
            } => {
                if arrow.is_some() && can_receive {
                    self.symbol(Kind::Arrow, "<-");
                }
                self.symbol(Kind::Chan, "chan");
                if let Some(arrow) = arrow
                    && !can_receive
                {
                    self.placed(arrow);
                }
                self.space();
                self.expression(value);
            }
            _ => {}
        }
    }

    /// Writes `target.name`, and returns whether the name went on a new line, which stays
    /// indented.
    fn selector(&mut self, target: Id, name: At, depth: u32) -> bool {
        self.value(target, depth);
        self.symbol(Kind::Dot, ".");
        let is_broken = self.state.position.line < self.line_of(name);
        if is_broken {
            self.blank(Blank::Indent);
            self.blank(Blank::Line);
        }
        self.placed(name);
        is_broken
    }

    fn callee(&mut self, function: Id, depth: u32) -> bool {
        if let Node::Selector { target, name } = self.tree.node(function) {
            return self.selector(target, name, depth);
        }
        self.value(function, depth);
        false
    }

    fn arguments(&mut self, list: List, open: At, ellipsis: Option<At>, close: At, depth: u32) {
        self.placed(open);
        let (before, after) = (self.line_of(open), self.line_of(close));
        if let Some(ellipsis) = ellipsis {
            let line = self.line_of(ellipsis);
            self.open_list(list, before, line, depth);
            self.placed(ellipsis);
            if line < after {
                self.comma();
                self.blank(Blank::Section);
            }
        } else {
            self.enclosed(list, before, after, depth);
        }
        self.placed(close);
    }

    /// Writes a list that no comma may follow.
    pub(super) fn open_list(&mut self, list: List, before: u32, after: u32, depth: u32) {
        self.list(
            list,
            Place {
                before,
                after,
                depth,
                ends_in_comma: false,
                indents: true,
            },
        );
    }

    /// Writes the elements of a composite literal. A comment before the closing brace adds no
    /// line break, which would need a comma, and no space unless the braces are empty.
    fn elements(&mut self, open: At, elements: List, close: At) {
        self.state.level += 1;
        self.placed(open);
        self.enclosed(elements, self.line_of(open), self.line_of(close), 1);
        self.blank(Blank::Indent);
        self.blank(Blank::Unindent);
        let (keeps_blank, keeps_break) = (self.state.keeps_blank, self.state.keeps_break);
        self.state.keeps_break = !keeps_break;
        self.state.keeps_blank ^= !elements.is_empty();
        self.placed(close);
        self.state.keeps_blank = keeps_blank;
        self.state.keeps_break = keeps_break;
        self.state.level -= 1;
    }

    fn literal(&mut self, at: At) {
        let text = self.text_of(at);
        let kind = self.kind_of(at);
        let is_number = matches!(kind, Kind::Integer | Kind::Float | Kind::Imaginary);
        match is_number.then(|| canonical_number(text)).flatten() {
            Some(number) => self.symbol(kind, &number),
            None => self.symbol(kind, text),
        }
    }

    /// The columns written since `start`, if that is the line of `at` in the source too.
    pub(super) fn distance(&self, at: At, start: u32) -> u32 {
        if self.line_of(at) == self.state.position.line {
            self.state.column.wrapping_sub(start)
        } else {
            u32::MAX / 2
        }
    }
}

/// Writes the prefix and exponent of a number in lower case, or returns `None` if they are.
pub(in crate::go) fn canonical_number(text: &str) -> Option<String> {
    if text.len() < 2 {
        return None;
    }
    let (prefix, digits) = text.split_at(2);
    let exponent = match prefix {
        "0x" | "0X" => 'P',
        "0b" | "0B" | "0o" | "0O" => '\0',
        _ if text.contains('E') => return Some(text.replacen('E', "e", 1)),
        _ if text.ends_with('i') && text.starts_with('0') && !text.contains(['.', 'e']) => {
            let number = text.trim_start_matches(['0', '_']);
            return Some(if number == "i" { "0i" } else { number }.to_owned());
        }
        _ => return None,
    };
    let is_canonical = !prefix.ends_with(char::is_uppercase) && !digits.contains(exponent);
    (!is_canonical).then(|| prefix.to_lowercase() + &digits.replacen(exponent, "p", 1))
}
