use memchr::memchr;
use xfmt_layout::display_width;

use super::{
    super::{
        node::{Kind, NONE, Node, flag},
        token::Kind as Token,
    },
    Writer,
};

const LONGEST_SHORT_REGEX: usize = 5;
const DEEPEST_SIMPLE_CALL: u32 = 2;

impl Writer<'_> {
    pub(super) fn width_of(&self, id: u32) -> usize {
        display_width(self.text_of(id))
    }

    /// Whether an argument is so plain that a call holding it needs no lines of its own.
    pub(super) fn is_simple_argument(&self, id: u32, depth: u32) -> bool {
        if id == NONE {
            return true;
        }
        if depth >= DEEPEST_SIMPLE_CALL {
            return false;
        }
        let mut id = id;
        loop {
            let node = self.tree.get(id);
            match node.kind {
                Kind::Member | Kind::NonNull => {}
                Kind::Index if self.is_simple_argument(node.b, depth) => {}
                Kind::Index => return false,
                _ => break,
            }
            id = node.a;
        }
        let node = self.tree.get(id);
        match node.kind {
            Kind::Regex => {
                let text = self.text_of(id);
                let end = memchr::memrchr(b'/', text).unwrap_or(1);
                display_width(&text[..end]) - 1 <= LONGEST_SHORT_REGEX
            }
            Kind::Name | Kind::Private | Kind::Number | Kind::String | Kind::Hole => true,
            Kind::Template => self.tree.list(node.a).all(|part| {
                if self.is(part, Kind::TemplateText) {
                    memchr(b'\n', self.text_of(part)).is_none()
                } else {
                    self.is_simple_argument(part, depth + 1)
                }
            }),
            Kind::Tagged => self.is_simple_argument(node.c, depth),
            Kind::Object => self.tree.list(node.a).all(|member| {
                let member = self.tree.get(member);
                match member.kind {
                    Kind::Shorthand => member.b == NONE,
                    Kind::Property => {
                        !member.has(flag::COMPUTED) && self.is_simple_argument(member.b, depth + 1)
                    }
                    _ => false,
                }
            }),
            Kind::Array => self
                .tree
                .list(node.a)
                .all(|item| self.is_simple_argument(item, depth + 1)),
            Kind::Call | Kind::New => {
                let arguments = self.tree.get(node.c).a;
                !self.is(node.a, Kind::Call)
                    && self.is_simple_argument(node.a, depth)
                    && self
                        .tree
                        .list(arguments)
                        .all(|item| self.is_simple_argument(item, depth + 1))
            }
            Kind::Unary => {
                matches!(
                    node.op,
                    Token::Not | Token::Minus | Token::Plus | Token::Tilde
                ) && self.is_simple_argument(node.a, depth)
            }
            Kind::Update => self.is_simple_argument(node.a, depth),
            _ => false,
        }
    }

    pub(super) fn is_probably_short_argument(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        match node.kind {
            Kind::Binary => {
                self.is_simple_argument(node.a, 0) && self.is_simple_argument(node.b, 0)
            }
            Kind::Regex => true,
            Kind::Cast => self.is_probably_short_argument(node.a) && self.is_plain_type(node.b),
            _ => self.is_simple_argument(id, 0),
        }
    }

    fn is_plain_type(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        match node.kind {
            Kind::TypeName => node.b == NONE,
            Kind::ArrayType => self.is_plain_type(node.a),
            _ => false,
        }
    }

    /// Whether a sole argument is too short for a break around it to help.
    fn is_short_argument(&self, id: u32) -> bool {
        let threshold = self.widths.line / 4;
        let node = self.tree.get(id);
        match node.kind {
            Kind::Name => self.width_of(id) <= threshold,
            Kind::Regex => {
                let text = self.text_of(id);
                memchr::memrchr(b'/', text).unwrap_or(1) - 1 <= threshold
            }
            Kind::String => self.width_of(id) <= threshold,
            Kind::Template => {
                let text = self.text_of(id);
                self.tree.get(node.a).next == NONE
                    && text.len() - 2 <= threshold
                    && memchr(b'\n', text).is_none()
            }
            Kind::Unary | Kind::NonNull => self.is_short_argument(node.a),
            Kind::Number => true,
            _ => false,
        }
    }

    /// Whether a chain of members and calls has no good place to break.
    pub(super) fn is_poorly_breakable(&self, id: u32) -> bool {
        let mut at = id;
        let mut calls = 0;
        loop {
            let node = self.tree.get(at);
            match node.kind {
                Kind::Member | Kind::Index | Kind::NonNull => {}
                Kind::Await | Kind::Yield if at == id => {}
                Kind::Call => {
                    calls += 1;
                    let first = self.tree.get(node.c).a;
                    let is_poor = first == NONE
                        || self.tree.get(first).next == NONE && self.is_short_argument(first);
                    if !is_poor || self.has_rich_type_arguments(node.b) {
                        return false;
                    }
                }
                Kind::Name if self.is_import(at) => return false,
                Kind::Name => return at != id && calls > 0 && !self.is_long_chain(calls),
                _ => return false,
            }
            if node.a == NONE {
                return false;
            }
            at = node.a;
        }
    }

    fn is_long_chain(&self, calls: usize) -> bool {
        calls > 2
    }

    pub(super) fn has_rich_type_arguments(&self, types: u32) -> bool {
        if types == NONE {
            return false;
        }
        let first = self.tree.get(types).a;
        if first == NONE {
            return false;
        }
        if self.tree.get(first).next != NONE {
            return true;
        }
        matches!(
            self.kind(first),
            Some(
                Kind::Union
                    | Kind::Intersection
                    | Kind::ObjectType
                    | Kind::MappedType
                    | Kind::ConditionalType
            )
        )
    }

    pub(super) fn is_member_chain(&self, id: u32) -> bool {
        let mut at = id;
        while matches!(self.kind(at), Some(Kind::Member | Kind::Index)) {
            at = self.tree.get(at).a;
        }
        at != id && self.is(at, Kind::Name)
    }

    pub(super) fn is_function(&self, id: u32) -> bool {
        matches!(self.kind(id), Some(Kind::Function | Kind::ArrowFunction))
    }

    pub(super) fn has_block_body(&self, node: &Node) -> bool {
        let body = if node.kind == Kind::ArrowFunction {
            node.b
        } else {
            node.c
        };
        self.is(body, Kind::Block)
    }
}
