use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node, flag},
    },
    Writer,
};

impl Writer<'_> {
    pub(super) fn element(&mut self, _id: u32, node: &Node) {
        if self.is_bare_element(self.parent_kind()) {
            return self.tag(node);
        }
        let is_rendered = self.is_rendered();
        let has_comment = self.has_comment_before(node.start);
        self.group(Group::Fits, |w| {
            if is_rendered {
                w.doc.break_parent();
            }
            w.doc.word_when("(", When::BROKEN);
            w.bracketed(When::ALWAYS, |w| {
                if has_comment {
                    w.leading_on_own_line(node.start);
                }
                w.tag(node);
            });
            w.doc.word_when(")", When::BROKEN);
        });
    }

    /// Whether this is an element that gets parentheses once it breaks, with its comments inside.
    pub(super) fn is_wrapped_element(&self, node: &Node) -> bool {
        node.kind == Kind::Element
            && !self.is_bare_element(self.path.last().and_then(|&parent| self.kind(parent)))
            && self.has_line_ending_comment(node.start)
    }

    fn is_bare_element(&self, parent: Option<Kind>) -> bool {
        match parent {
            Some(
                Kind::Array
                | Kind::Attribute
                | Kind::Element
                | Kind::JsxExpression
                | Kind::ExpressionStatement
                | Kind::Call
                | Kind::New
                | Kind::Conditional,
            )
            | None => true,
            Some(_) => false,
        }
    }

    /// Whether an arrow function in a JSX expression returns the element, as in `list.map(...)`.
    fn is_rendered(&self) -> bool {
        let kind = |distance| self.ancestor(distance).map(|(_, node)| node.kind);
        kind(0) == Some(Kind::ArrowFunction)
            && kind(1) == Some(Kind::Call)
            && kind(2) == Some(Kind::JsxExpression)
    }

    fn tag(&mut self, node: &Node) {
        if node.has(flag::SELF_CLOSING) {
            return self.opening(node);
        }
        if self.is_empty_element(node) {
            self.opening(node);
            return self.closing_tag(node);
        }
        let only = self.get(node.d);
        let holds_template = only.next == NONE
            && only.kind == Kind::JsxExpression
            && matches!(self.kind(only.a), Some(Kind::Template | Kind::Tagged));
        if holds_template {
            self.opening(node);
            self.node(node.d);
            return self.closing_tag(node);
        }
        self.element_with_children(node);
    }

    fn is_empty_element(&self, node: &Node) -> bool {
        if node.d == NONE {
            return true;
        }
        let only = self.tree.get(node.d);
        let text = self.text_of(node.d);
        only.next == NONE
            && only.kind == Kind::JsxText
            && text.contains(&b'\n')
            && text.trim_ascii().is_empty()
    }

    pub(super) fn closing_tag(&mut self, node: &Node) {
        self.word("</");
        if node.a != NONE {
            self.verbatim(node.a);
        }
        self.word(">");
    }

    pub(super) fn opening(&mut self, node: &Node) {
        let is_closed = node.has(flag::SELF_CLOSING);
        if node.c == NONE {
            self.word("<");
            self.node(node.a);
            self.node(node.b);
            return self.word(if is_closed { " />" } else { ">" });
        }
        let first = self.get(node.c);
        let text = self.attribute_text(&first);
        let is_lone_text = first.next == NONE
            && text.is_some_and(|text| !text.contains(&b'\n'))
            && !self.has_comment_before(first.start);
        self.group(Group::Fits, |w| {
            w.word("<");
            w.node(node.a);
            w.node(node.b);
            if is_lone_text {
                w.word(" ");
                w.node(node.c);
                return w.word(if is_closed { " />" } else { ">" });
            }
            let has_long_text = w.tree.list(node.c).any(|attribute| {
                w.attribute_text(w.tree.get(attribute))
                    .is_some_and(|text| text.contains(&b'\n'))
            });
            if has_long_text {
                w.doc.break_parent();
            }
            w.doc.indent(When::ALWAYS);
            w.list(node.c, |w, item, child| {
                w.doc.line(true, When::ALWAYS);
                if w.has_comment_before(child.start) {
                    w.leading_on_own_line(child.start);
                }
                w.node(item);
                if child.next != NONE {
                    w.trailing(child.end, w.get(child.next).start);
                } else if w.has_comment_before(node.end) {
                    let end = w.opening_end(child.end);
                    w.trailing_last(child.end, end);
                    w.closing(end);
                }
            });
            w.doc.dedent(When::ALWAYS);
            if is_closed {
                w.doc.line(true, When::ALWAYS);
                w.word("/>");
            } else {
                w.doc.line(false, When::ALWAYS);
                w.word(">");
            }
        });
    }

    /// Where the opening tag ends, after its last attribute.
    fn opening_end(&self, from: u32) -> u32 {
        let mut at = from;
        for comment in self.comments_until(u32::MAX) {
            if memchr::memchr(b'>', self.slice(at, comment.start.max(at))).is_some() {
                break;
            }
            at = comment.end;
        }
        let rest = &self.source[at as usize..];
        at + memchr::memchr(b'>', rest).unwrap_or(0) as u32
    }

    fn attribute_text(&self, attribute: &Node) -> Option<&[u8]> {
        (attribute.kind == Kind::Attribute && self.is(attribute.b, Kind::String))
            .then(|| self.text_of(attribute.b))
    }

    pub(super) fn attribute(&mut self, node: &Node) {
        self.node(node.a);
        if node.b == NONE {
            return;
        }
        self.word("=");
        let value = self.get(node.b);
        if value.kind == Kind::String {
            self.attribute_string(value.start, value.end);
        } else {
            self.node(node.b);
        }
    }

    pub(super) fn jsx_spread(&mut self, node: &Node) {
        self.word("{...");
        self.node(node.a);
        self.word("}");
    }

    pub(super) fn jsx_expression(&mut self, node: &Node) {
        if node.a == NONE {
            let has_line_comment = self.has_line_comment_in(node.start, node.end);
            self.word("{");
            if has_line_comment {
                self.indented(|w| {
                    w.doc.hard_line(false);
                    w.dangling(node.end);
                });
                self.doc.hard_line(false);
            } else {
                self.dangling(node.end);
            }
            return self.word("}");
        }
        let has_comment = self.has_comment_before(node.end)
            && self.has_comment_in(node.start, node.end)
            && self.has_outer_comment(node);
        if !has_comment && self.is_inlined_in_jsx(node.a) {
            self.word("{");
            self.node(node.a);
            self.doc.boundary();
            return self.word("}");
        }
        self.group(Group::Fits, |w| {
            w.word("{");
            w.bracketed(When::ALWAYS, |w| {
                w.node(node.a);
                w.trailing_last(w.get(node.a).end, node.end - 1);
                w.closing(node.end - 1);
            });
            w.doc.boundary();
            w.word("}");
        });
    }

    fn has_outer_comment(&self, node: &Node) -> bool {
        let value = self.tree.get(node.a);
        self.has_comment_in(node.start, value.start) || self.has_comment_in(value.end, node.end)
    }

    fn is_inlined_in_jsx(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        let is_child = self.parent_kind() == Some(Kind::Element);
        match node.kind {
            Kind::Array
            | Kind::Object
            | Kind::ArrowFunction
            | Kind::Call
            | Kind::Function
            | Kind::Template
            | Kind::Tagged => true,
            Kind::Await => self.is_inlined_in_jsx(node.a) || self.is(node.a, Kind::Element),
            Kind::Conditional | Kind::Binary => is_child,
            _ => false,
        }
    }
}
