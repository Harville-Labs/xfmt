use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node, flag},
    },
    Place, Writer,
};

const MODIFIERS: [(u32, &str); 12] = [
    (flag::DECLARE, "declare "),
    (flag::PUBLIC, "public "),
    (flag::PRIVATE, "private "),
    (flag::PROTECTED, "protected "),
    (flag::STATIC, "static "),
    (flag::ABSTRACT, "abstract "),
    (flag::OVERRIDE, "override "),
    (flag::READONLY, "readonly "),
    (flag::ACCESSOR, "accessor "),
    (flag::ASYNC, "async "),
    (flag::GET, "get "),
    (flag::SET, "set "),
];

/// What turns a constructor's parameter into a field.
const PROPERTY_MODIFIERS: u32 =
    flag::PUBLIC | flag::PRIVATE | flag::PROTECTED | flag::READONLY | flag::OVERRIDE;

impl Writer<'_> {
    pub(super) fn modifiers(&mut self, node: &Node) {
        for (flag, text) in MODIFIERS {
            if node.has(flag) {
                self.word(text);
            }
        }
    }

    pub(super) fn function(&mut self, node: &Node, place: Place) {
        if node.has(flag::DECLARE) {
            self.word("declare ");
        }
        if node.has(flag::ASYNC) {
            self.word("async ");
        }
        self.word("function");
        if node.has(flag::GENERATOR) {
            self.word("*");
        }
        self.word(" ");
        self.node(node.a);
        let has_siblings = self
            .ancestor(0)
            .is_some_and(|(_, call)| self.tree.count(self.tree.get(call.c).a) > 1);
        let place = if has_siblings || self.has_plain_parameters(node.b) {
            place
        } else {
            Place::Elsewhere
        };
        self.signature_of(node.b, place);
        if node.c == NONE {
            return self.word(";");
        }
        self.word(" ");
        self.function_body(node.c);
    }

    /// Whether every parameter is a name alone.
    fn has_plain_parameters(&self, signature: u32) -> bool {
        let first = self.tree.get(self.tree.get(signature).b).a;
        self.tree.list(first).all(|parameter| {
            let parameter = self.tree.get(parameter);
            self.is(parameter.a, Kind::Name)
                && !parameter.has(flag::REST)
                && (parameter.b, parameter.c) == (NONE, NONE)
        })
    }

    /// Writes a body, with the comments between it and the signature.
    fn function_body(&mut self, body: u32) {
        let start = self.get(body).start;
        if self.has_comment_before(start) && !self.has_line_ending_comment(start) {
            self.leading(start);
        }
        self.node(body);
    }

    pub(super) fn method(&mut self, node: &Node) {
        self.member_decorators(node);
        self.modifiers(node);
        if node.has(flag::GENERATOR) {
            self.word("*");
        }
        self.key(node.a, node.has(flag::COMPUTED));
        self.optional_mark(node);
        self.signature_of(node.b, Place::Elsewhere);
        if node.c != NONE {
            self.word(" ");
            self.function_body(node.c);
        } else if !self.is_in_object() {
            self.word(";");
        }
    }

    fn is_in_object(&self) -> bool {
        self.parent_kind() == Some(Kind::Object)
    }

    pub(super) fn optional_mark(&mut self, node: &Node) {
        if node.has(flag::OPTIONAL) {
            self.word("?");
        } else if node.has(flag::DEFINITE) {
            self.word("!");
        }
    }

    pub(super) fn signature_of(&mut self, id: u32, place: Place) {
        let node = self.get(id);
        self.signature(id, &node, place);
    }

    /// Writes type parameters, parameters and a return type.
    pub(super) fn signature(&mut self, _id: u32, node: &Node, place: Place) {
        let group = match place {
            Place::Hugged(id) => Group::FlatInHug(id),
            _ => Group::Fits,
        };
        let is_apart = matches!(
            self.path.last().and_then(|&function| self.kind(function)),
            Some(Kind::Function | Kind::Method | Kind::MethodSignature)
        );
        if is_apart {
            self.node(node.a);
        }
        self.group(group, |w| {
            if !is_apart {
                w.node(node.a);
            }
            let parameters = w.get(node.b);
            let is_grouped = w.groups_parameters(node, &parameters);
            if is_grouped {
                w.doc.open(Group::Fits);
            }
            w.parameters(&parameters, node.b);
            if is_grouped {
                w.doc.close();
            }
            if node.c != NONE {
                w.trailing(parameters.end, w.get(node.c).start);
                w.word(": ");
                w.node(node.c);
            }
        });
    }

    /// Whether a return type is an object, or holds one that breaks.
    fn is_broken_type(&self, id: u32) -> bool {
        matches!(self.kind(id), Some(Kind::ObjectType | Kind::MappedType)) || self.will_break(id)
    }

    /// Whether a type holds an object that is opened in the source.
    fn will_break(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        match node.kind {
            Kind::ObjectType | Kind::MappedType => node.has(flag::OPENED),
            Kind::TypeName => self.will_break(node.b),
            Kind::TypeArguments | Kind::Union | Kind::Intersection | Kind::Tuple => {
                self.tree.list(node.a).any(|item| self.will_break(item))
            }
            Kind::ArrayType | Kind::TypeOperator => self.will_break(node.a),
            _ => false,
        }
    }

    /// Whether the parameters should break only after the return type has.
    pub(super) fn groups_parameters(&self, node: &Node, parameters: &Node) -> bool {
        let has_plain_types = node.a == NONE || {
            let first = self.tree.get(self.tree.get(node.a).a);
            first.next == NONE && first.b == NONE && first.c == NONE
        };
        let is_arrow = self
            .path
            .last()
            .is_some_and(|&id| self.is(id, Kind::ArrowFunction));
        has_plain_types
            && !is_arrow
            && parameters.a != NONE
            && self.tree.get(parameters.a).next == NONE
            && self.is_broken_type(node.c)
    }

    pub(super) fn parameters(&mut self, node: &Node, id: u32) {
        let close = if node.has(flag::OPENED) {
            node.end
        } else {
            node.end - 1
        };
        let is_test = std::mem::take(&mut self.is_test_argument);
        if node.a == NONE {
            return self.empty("(", ")", node.end);
        }
        if is_test || self.hugs_parameter(id) {
            self.word("(");
            self.list(node.a, |w, item, child| {
                w.node(item);
                if child.next != NONE {
                    w.word(", ");
                }
            });
            self.trailing_last(close, close);
            return self.word(")");
        }
        if self.has_property_parameters(node.a) {
            self.doc.break_parent();
        }
        self.word("(");
        self.bracketed(When::BROKEN, |w| {
            w.list(node.a, |w, item, child| {
                w.node(item);
                if child.next == NONE {
                    w.trailing_last(child.end, close);
                    if !child.has(flag::REST) {
                        w.doc.word_when(",", When::BROKEN);
                    }
                    return;
                }
                let next = w.get(child.next).start;
                w.trailing(child.end, next);
                w.word(",");
                w.doc.line(true, When::BROKEN);
                if w.is_blank_before(w.next_position(next)) {
                    w.doc.break_parent();
                    w.doc.line(false, When::BROKEN);
                }
            });
            w.closing(close);
        });
        self.word(")");
    }

    /// Whether a constructor declares fields among several parameters.
    fn has_property_parameters(&self, first: u32) -> bool {
        self.tree.get(first).next != NONE
            && self
                .tree
                .list(first)
                .any(|parameter| self.tree.get(parameter).has(PROPERTY_MODIFIERS))
    }

    /// Whether the only parameter brings its own brackets, which then open with the list's.
    pub(super) fn hugs_parameter(&self, parameters: u32) -> bool {
        let list = self.tree.get(parameters);
        if list.a == NONE {
            return false;
        }
        let parameter = self.tree.get(list.a);
        if parameter.next != NONE
            || parameter.has(flag::REST)
            || parameter.e != NONE
            || parameter.has(PROPERTY_MODIFIERS)
            || self.has_comment_in(list.start, list.end) && self.has_edge_comment(list, parameter)
        {
            return false;
        }
        let is_plain_default = parameter.c == NONE || {
            let default = self.tree.get(parameter.c);
            default.kind == Kind::Name
                || matches!(default.kind, Kind::Object | Kind::Array) && default.a == NONE
        };
        match self.kind(parameter.a) {
            Some(Kind::Object) => is_plain_default,
            Some(Kind::Array) => is_plain_default,
            _ => {
                parameter.c == NONE
                    && matches!(
                        self.kind(parameter.b),
                        Some(Kind::ObjectType | Kind::MappedType)
                    )
            }
        }
    }

    fn has_edge_comment(&self, list: &Node, parameter: &Node) -> bool {
        self.has_comment_in(list.start, parameter.start)
            || self.has_comment_in(parameter.end, list.end)
    }

    pub(super) fn parameter(&mut self, node: &Node) {
        self.parameter_decorators(node.e);
        self.modifiers(node);
        if node.has(flag::REST) {
            self.word("...");
        }
        let is_pattern = self.is(node.a, Kind::Object)
            && self
                .ancestor(0)
                .is_none_or(|(_, function)| !self.hugs_parameter(self.parameters_of(&function)));
        if is_pattern {
            self.doc.open(Group::Fits);
        }
        self.node(node.a);
        self.optional_mark(node);
        self.annotation(node.b);
        if node.c != NONE {
            self.word(" = ");
            self.node(node.c);
        }
        if is_pattern {
            self.doc.close();
        }
    }

    fn parameter_decorators(&mut self, first: u32) {
        self.list(first, |w, item, child| {
            w.node(item);
            let rest = &w.source[child.end as usize..];
            let spaces = rest.iter().take_while(|byte| byte.is_ascii_whitespace());
            if spaces.clone().any(|&byte| byte == b'\n') {
                w.doc.hard_line(false);
            } else {
                w.word(" ");
            }
        });
    }
}
