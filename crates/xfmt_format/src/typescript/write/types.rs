use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node, flag},
    },
    Place, Writer,
};

impl Writer<'_> {
    pub(super) fn type_(&mut self, id: u32, node: &Node) {
        match node.kind {
            Kind::TypeName => {
                self.node(node.a);
                self.node(node.b);
            }
            Kind::Qualified => {
                self.node(node.a);
                self.word(".");
                self.node(node.b);
            }
            Kind::ArrayType => {
                self.node(node.a);
                self.word("[]");
            }
            Kind::IndexedType => {
                self.node(node.a);
                self.word("[");
                self.node(node.b);
                self.word("]");
            }
            Kind::Tuple => self.tuple(node),
            Kind::TupleMember => {
                if node.has(flag::REST) {
                    self.word("...");
                }
                self.node(node.a);
                self.optional_mark(node);
                self.annotation(node.b);
            }
            Kind::OptionalType => {
                self.node(node.a);
                self.word("?");
            }
            Kind::RestType => {
                self.word("...");
                self.node(node.a);
            }
            Kind::Union => self.union(id, node),
            Kind::Intersection => self.intersection(node),
            Kind::FunctionType => self.function_type(node),
            Kind::Infer => {
                self.word("infer ");
                self.node(node.a);
                if node.b != NONE {
                    self.word(" extends ");
                    self.node(node.b);
                }
            }
            Kind::TypeOperator => {
                self.node(node.b);
                self.word(" ");
                self.node(node.a);
            }
            Kind::TypeQuery => {
                self.word("typeof ");
                self.node(node.a);
                self.node(node.b);
            }
            Kind::ImportType => self.import_type(node),
            Kind::ObjectType => self.object_type(node),
            Kind::MappedType => self.mapped_type(node),
            Kind::Predicate => {
                if node.has(flag::ASSERTS) {
                    self.word("asserts ");
                }
                self.node(node.a);
                if node.b != NONE {
                    self.word(" is ");
                    self.node(node.b);
                }
            }
            Kind::PropertySignature => {
                self.type_member_head(node);
                self.annotation(node.b);
            }
            Kind::MethodSignature => {
                self.type_member_head(node);
                self.signature_of(node.b, Place::Elsewhere);
            }
            Kind::CallSignature => {
                if node.has(flag::NEW) {
                    self.word("new ");
                }
                self.signature_of(node.a, Place::Elsewhere);
            }
            Kind::IndexSignature => self.index_signature(node),
            Kind::TypeParameters => self.type_parameters(node),
            Kind::TypeParameter => self.type_parameter(node),
            Kind::TypeArguments => self.type_arguments(node),
            Kind::Parameter => self.parameter(node),
            Kind::Field => self.field(node),
            Kind::StaticBlock => {
                self.word("static ");
                self.node(node.a);
            }
            _ => {}
        }
    }

    fn type_member_head(&mut self, node: &Node) {
        self.modifiers(node);
        self.key(node.a, node.has(flag::COMPUTED));
        self.optional_mark(node);
    }

    fn index_signature(&mut self, node: &Node) {
        self.modifiers(node);
        self.word("[");
        self.node(node.a);
        self.annotation(node.b);
        self.word("]");
        self.annotation(node.c);
        if matches!(self.parent_kind(), Some(Kind::ClassBody)) {
            self.word(";");
        }
    }

    fn tuple(&mut self, node: &Node) {
        if node.a == NONE {
            return self.empty("[", "]", node.end);
        }
        self.group(Group::Fits, |w| {
            w.word("[");
            w.bracketed(When::BROKEN, |w| {
                w.list(node.a, |w, item, child| {
                    w.node(item);
                    if child.next == NONE {
                        w.trailing_last(child.end, node.end - 1);
                        w.doc.word_when(",", When::BROKEN);
                        return;
                    }
                    let next = w.get(child.next).start;
                    w.trailing(child.end, next);
                    w.word(",");
                    w.doc.line(true, When::BROKEN);
                });
                w.closing(node.end - 1);
            });
            w.word("]");
        });
    }

    fn function_type(&mut self, node: &Node) {
        if node.has(flag::ABSTRACT) {
            self.word("abstract ");
        }
        if node.has(flag::NEW) {
            self.word("new ");
        }
        let signature = self.get(node.a);
        self.group(Group::Fits, |w| {
            w.node(signature.a);
            let id = signature.b;
            let parameters = w.get(id);
            let is_grouped = w.groups_parameters(&signature, &parameters);
            if is_grouped {
                w.doc.open(Group::Fits);
            }
            w.parameters(&parameters, id);
            if is_grouped {
                w.doc.close();
            }
            w.word(" => ");
            w.node(signature.c);
        });
    }

    fn import_type(&mut self, node: &Node) {
        if node.has(flag::TYPE) {
            self.word("typeof ");
        }
        self.word("import(");
        self.node(node.a);
        if node.b != NONE {
            self.word(", ");
            self.node(node.b);
        }
        self.word(")");
        if node.c != NONE {
            self.word(".");
            self.node(node.c);
        }
        self.node(node.d);
    }

    fn object_type(&mut self, node: &Node) {
        let is_interface = self.parent_kind() == Some(Kind::Interface);
        if is_interface && node.a == NONE {
            return self.empty("{", "}", node.end);
        }
        let is_open = self.is_annotation_of_hugged_parameter();
        let is_broken =
            is_interface || node.has(flag::OPENED) && (!is_open || self.is_in_constructor());
        self.members(node, is_broken, is_open, |w, is_last| {
            if is_last {
                w.doc.word_when(";", When::BROKEN);
            } else {
                w.word(";");
            }
        });
    }

    /// Whether this type annotates the one parameter whose brackets open with the list's.
    fn is_annotation_of_hugged_parameter(&self) -> bool {
        let Some((_, parameter)) = self.ancestor(0) else {
            return false;
        };
        parameter.kind == Kind::Parameter
            && self
                .ancestor(1)
                .is_some_and(|(_, function)| self.hugs_parameter(self.parameters_of(&function)))
    }

    /// Whether the parameter around the node being written belongs to a constructor.
    fn is_in_constructor(&self) -> bool {
        self.ancestor(1).is_some_and(|(_, function)| {
            function.kind == Kind::Method && self.text_of(function.a) == b"constructor"
        })
    }

    pub(super) fn parameters_of(&self, function: &Node) -> u32 {
        let signature = match function.kind {
            Kind::Method | Kind::Function | Kind::MethodSignature => function.b,
            _ => function.a,
        };
        self.tree.get(signature).b
    }

    fn mapped_type(&mut self, node: &Node) {
        let group = if node.has(flag::OPENED) {
            Group::Broken
        } else {
            Group::Fits
        };
        self.group(group, |w| {
            w.word("{");
            w.doc.indent(When::ALWAYS);
            w.doc.line(true, When::ALWAYS);
            w.leading(w.get(node.a).start);
            if node.has(flag::PLUS) {
                w.word("+readonly ");
            } else if node.has(flag::MINUS_READONLY) {
                w.word("-readonly ");
            } else if node.has(flag::READONLY) {
                w.word("readonly ");
            }
            w.word("[");
            w.node(node.a);
            w.word(" in ");
            w.node(node.b);
            if node.c != NONE {
                w.word(" as ");
                w.node(node.c);
            }
            w.word("]");
            if node.has(flag::MINUS_OPTIONAL) {
                w.word("-?");
            } else if node.has(flag::DEFINITE) {
                w.word("+?");
            } else if node.has(flag::OPTIONAL) {
                w.word("?");
            }
            w.annotation(node.d);
            w.doc.word_when(";", When::BROKEN);
            let last = if node.d == NONE { node.b } else { node.d };
            w.trailing_last(w.get(last).end, node.end - 1);
            w.closing(node.end - 1);
            w.doc.dedent(When::ALWAYS);
            w.doc.line(true, When::ALWAYS);
            w.word("}");
        });
    }

    fn type_parameter(&mut self, node: &Node) {
        if node.has(flag::CONST) {
            self.word("const ");
        }
        if node.has(flag::IN) {
            self.word("in ");
        }
        if node.has(flag::OUT) {
            self.word("out ");
        }
        self.node(node.a);
        if node.b != NONE {
            self.word(" extends ");
            self.node(node.b);
        }
        if node.c != NONE {
            self.word(" = ");
            self.node(node.c);
        }
    }

    fn type_parameters(&mut self, node: &Node) {
        let is_ambiguous = self.has_jsx
            && self.parent_kind() == Some(Kind::ArrowFunction)
            && self
                .tree
                .nodes
                .get(node.a as usize)
                .is_some_and(|only| only.next == NONE && only.b == NONE);
        self.angle_list(node, true, is_ambiguous);
    }

    fn type_arguments(&mut self, node: &Node) {
        let only = self.tree.get(node.a);
        let is_inline = only.next == NONE && (only.kind == Kind::String || self.hugs_type(node.a));
        if is_inline && !self.has_comment_between(node) {
            self.word("<");
            self.node(node.a);
            return self.word(">");
        }
        self.angle_list(node, false, false);
    }

    fn angle_list(&mut self, node: &Node, allows_comma: bool, is_ambiguous: bool) {
        self.group(Group::Fits, |w| {
            w.word("<");
            w.bracketed(When::ALWAYS, |w| {
                w.list(node.a, |w, item, child| {
                    w.node(item);
                    if child.next == NONE {
                        w.trailing_last(child.end, node.end - 1);
                        if is_ambiguous {
                            w.word(",");
                        } else if allows_comma {
                            w.doc.word_when(",", When::BROKEN);
                        }
                        return;
                    }
                    w.trailing(child.end, w.get(child.next).start);
                    w.word(",");
                    w.doc.line(true, When::ALWAYS);
                });
                w.closing(node.end - 1);
            });
            w.word(">");
        });
    }
}
