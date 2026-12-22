use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node, flag},
        token::Kind as Token,
    },
    Place, Writer,
};

/// How many nodes may hold each other, which bounds the stack.
const MAX_DEPTH: u32 = 600;

impl<'a> Writer<'a> {
    /// Writes a node with its comments and the parentheses it needs.
    pub(super) fn node(&mut self, id: u32) {
        if id == NONE {
            return;
        }
        let node = self.get(id);
        let keeps_comments = node.kind == Kind::Block || self.is_wrapped_element(node);
        let is_off =
            !keeps_comments && self.has_comment_before(node.start) && self.leading(node.start);
        self.uncommented(id, node, is_off);
    }

    /// Writes a node that starts a line of its own.
    pub(super) fn line_node(&mut self, id: u32) {
        let node = self.get(id);
        let is_off = self.has_comment_before(node.start) && self.leading_on_own_line(node.start);
        self.uncommented(id, node, is_off);
    }

    fn uncommented(&mut self, id: u32, node: &Node, is_off: bool) {
        if self.depth >= MAX_DEPTH {
            self.too_deep_at.get_or_insert(node.start);
            return;
        }
        self.depth += 1;
        self.with_parentheses(id, node, is_off);
        self.depth -= 1;
    }

    fn with_parentheses(&mut self, id: u32, node: &Node, is_off: bool) {
        let needs_parentheses = self.needs_parentheses(id, node);
        if needs_parentheses && !is_off && self.is_used_at_once(id, node) {
            self.word("(");
            self.group(Group::Fits, |w| {
                w.bracketed(When::ALWAYS, |w| {
                    w.path.push(id);
                    w.inner(id, node);
                    w.path.pop();
                    w.trailing_last(node.end, w.closing_parenthesis(node));
                });
            });
            return self.word(")");
        }
        if needs_parentheses {
            self.word("(");
        }
        if is_off {
            self.untouched(node.start, node.end);
        } else {
            self.path.push(id);
            self.inner(id, node);
            self.path.pop();
        }
        if needs_parentheses {
            self.trailing_last(node.end, self.closing_parenthesis(node));
            self.word(")");
        }
    }

    /// Whether this is an `await` or a cast whose result is used at once, as in `(await a).b`.
    fn is_used_at_once(&self, id: u32, node: &Node) -> bool {
        matches!(node.kind, Kind::Await | Kind::Cast)
            && self.path.last().is_some_and(|&parent| {
                let parent = self.tree.get(parent);
                parent.a == id
                    && matches!(
                        parent.kind,
                        Kind::Member | Kind::Index | Kind::Call | Kind::New
                    )
            })
    }

    pub(super) fn closing_parenthesis(&self, node: &Node) -> u32 {
        if node.has(flag::PARENTHESIZED) {
            self.find_after(node.end, b")")
        } else {
            node.end
        }
    }

    pub(super) fn list(&mut self, first: u32, mut write: impl FnMut(&mut Self, u32, &'a Node)) {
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
            Kind::Signature => self.signature(node, Place::Elsewhere),
            Kind::Class => self.class(node),
            Kind::Unary => self.unary(node),
            Kind::Update => self.update(node),
            Kind::Binary => self.binary(id, node),
            Kind::Assignment => self.assignment(node),
            Kind::Conditional | Kind::ConditionalType => self.conditional(id, node),
            Kind::Sequence => self.sequence(node),
            Kind::Parenthesized => self.parenthesized(node),
            Kind::Call => self.call(id, node),
            Kind::New => self.construct(node),
            Kind::Member | Kind::Index | Kind::NonNull | Kind::Tagged | Kind::Instantiation => {
                self.member(id);
            }
            Kind::Cast => {
                self.node(node.a);
                self.trailing(self.get(node.a).end, self.get(node.b).start);
                self.word(" ");
                self.token(node.op);
                self.word(" ");
                self.node(node.b);
            }
            Kind::TypeAssertion => self.type_assertion(node),
            Kind::Await => {
                self.word("await ");
                self.node(node.a);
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
            Kind::Element => self.element(node),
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

    fn type_assertion(&mut self, node: &Node) {
        self.word("<");
        self.node(node.a);
        self.word(">");
        if matches!(
            self.kind(node.b),
            Some(Kind::Object | Kind::Array | Kind::Call)
        ) {
            return self.node(node.b);
        }
        self.group(Group::Fits, |w| {
            w.doc.word_when("(", When::BROKEN);
            w.bracketed(When::ALWAYS, |w| w.node(node.b));
            w.doc.word_when(")", When::BROKEN);
        });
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
