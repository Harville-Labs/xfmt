use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node, flag},
        token::Kind as Token,
    },
    Place, Writer,
};

impl Writer<'_> {
    /// Writes a node with its comments and the parentheses it needs.
    pub(super) fn node(&mut self, id: u32) {
        if id == NONE {
            return;
        }
        let node = self.get(id);
        let is_off = node.kind != Kind::Block
            && self.has_comment_before(node.start)
            && self.leading(node.start);
        let needs_parentheses = self.needs_parentheses(id, &node);
        if needs_parentheses {
            self.word("(");
        }
        if is_off {
            self.untouched(node.start, node.end);
        } else {
            self.path.push(id);
            self.inner(id, &node);
            self.path.pop();
        }
        if needs_parentheses {
            self.trailing_last(node.end, self.closing_parenthesis(&node));
            self.word(")");
        }
    }

    fn closing_parenthesis(&self, node: &Node) -> u32 {
        if node.has(flag::PARENTHESIZED) {
            let rest = &self.source[node.end as usize..];
            let at = memchr::memchr(b')', rest).unwrap_or(0);
            node.end + at as u32
        } else {
            node.end
        }
    }

    pub(super) fn list(&mut self, first: u32, mut write: impl FnMut(&mut Self, u32, Node)) {
        let mut at = first;
        while at != NONE {
            let node = self.get(at);
            write(self, at, node);
            at = node.next;
        }
    }

    fn inner(&mut self, id: u32, node: &Node) {
        let place = std::mem::replace(&mut self.place, Place::Elsewhere);
        match node.kind {
            Kind::Name | Kind::Private => self.doc.text(self.source, node.start, node.end),
            Kind::Regex => self.regex(node.start, node.end),
            Kind::Number => self.number(node.start, node.end),
            Kind::String => self.string(node.start, node.end),
            Kind::Template => self.template(node),
            Kind::TemplateText | Kind::JsxText => {
                self.doc.long_text(self.source, node.start, node.end);
            }
            Kind::Hole => {}
            Kind::Array => self.array(node),
            Kind::Object => self.object(node),
            Kind::Property => self.property(node),
            Kind::Shorthand => self.shorthand(node),
            Kind::Spread if self.parent_kind() == Some(Kind::Element) => self.jsx_spread(node),
            Kind::Spread => {
                self.word("...");
                self.node(node.a);
            }
            Kind::Method => self.method(node),
            Kind::Function => self.function(node, place),
            Kind::ArrowFunction => self.arrow(id, node, place),
            Kind::Signature => self.signature(id, node, Place::Elsewhere),
            Kind::Class => self.class(node),
            Kind::Unary => self.unary(node),
            Kind::Update => self.update(node),
            Kind::Binary => self.binary(id, node),
            Kind::Assignment => self.assignment(id, node),
            Kind::Conditional | Kind::ConditionalType => self.conditional(id, node),
            Kind::Sequence => self.sequence(node),
            Kind::Parenthesized => self.parenthesized(node),
            Kind::Call => self.call(id, node),
            Kind::New => self.construct(id, node),
            Kind::Member | Kind::Index | Kind::NonNull | Kind::Tagged | Kind::Instantiation => {
                self.member(id, node);
            }
            Kind::Cast => {
                self.node(node.a);
                self.trailing(self.get(node.a).end, self.get(node.b).start);
                self.word(" ");
                self.token(node.op);
                self.word(" ");
                self.node(node.b);
            }
            Kind::TypeAssertion => {
                self.word("<");
                self.node(node.a);
                self.word(">");
                self.node(node.b);
            }
            Kind::Await => {
                self.word("await ");
                self.awaited(node.a);
            }
            Kind::Yield => {
                self.word(if node.has(flag::GENERATOR) {
                    "yield*"
                } else {
                    "yield"
                });
                if node.a != NONE {
                    self.word(" ");
                    self.node(node.a);
                }
            }
            Kind::Element => self.element(id, node),
            Kind::JsxExpression => self.jsx_expression(node),
            Kind::Attribute => self.attribute(node),
            Kind::Decorator => {
                self.word("@");
                self.node(node.a);
            }
            kind if kind as u8 >= Kind::ExpressionStatement as u8 => self.statement(id, node),
            _ => self.type_(id, node),
        }
    }

    fn parenthesized(&mut self, node: &Node) {
        self.word("(");
        if matches!(self.kind(node.a), Some(Kind::Object | Kind::Array)) {
            self.node(node.a);
        } else {
            self.group(Group::Fits, |w| {
                w.bracketed(When::ALWAYS, |w| {
                    w.node(node.a);
                    w.trailing_last(w.get(node.a).end, node.end - 1);
                });
            });
        }
        self.word(")");
    }

    fn unary(&mut self, node: &Node) {
        self.token(node.op);
        if matches!(node.op, Token::Typeof | Token::Void | Token::Delete) {
            self.word(" ");
        }
        if self.has_comment_before(self.get(node.a).start) {
            self.word("(");
            self.group(Group::Fits, |w| {
                w.bracketed(When::BROKEN, |w| w.node(node.a));
            });
            self.word(")");
        } else {
            self.node(node.a);
        }
    }

    fn update(&mut self, node: &Node) {
        if node.has(flag::PREFIX) {
            self.token(node.op);
        }
        self.node(node.a);
        if !node.has(flag::PREFIX) {
            self.token(node.op);
        }
    }

    /// Writes the operand of `await`, on lines of its own when the result is used at once.
    fn awaited(&mut self, operand: u32) {
        self.node(operand);
    }

    fn sequence(&mut self, node: &Node) {
        let is_statement = matches!(
            self.parent_kind(),
            Some(Kind::ExpressionStatement | Kind::For)
        );
        self.group(Group::Fits, |w| {
            let mut is_first = true;
            w.list(node.a, |w, item, node| {
                if is_statement && !is_first {
                    w.doc.indent(When::ALWAYS);
                }
                if !is_first {
                    w.doc.line(true, When::ALWAYS);
                }
                w.node(item);
                if node.next != NONE {
                    w.trailing(node.end, w.get(node.next).start);
                    w.word(",");
                }
                if is_statement && !is_first {
                    w.doc.dedent(When::ALWAYS);
                }
                is_first = false;
            });
        });
    }
}
