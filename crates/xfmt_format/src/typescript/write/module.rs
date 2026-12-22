use super::{
    super::{
        layout::{FLAT, Group, When},
        node::{Kind, NONE, Node, flag},
    },
    Writer,
    assignment::Side,
};

impl Writer<'_> {
    pub(super) fn declaration(&mut self, _id: u32, node: &Node) {
        match node.kind {
            Kind::Variables => self.variables(node),
            Kind::Declarator => self.declarator(node),
            Kind::Import => self.import(node),
            Kind::Namespace => {
                self.word("*");
                if node.a != NONE {
                    self.word(" as ");
                    self.node(node.a);
                }
            }
            Kind::Specifiers => self.specifiers(node),
            Kind::Specifier => {
                if node.has(flag::TYPE) {
                    self.word("type ");
                }
                self.node(node.a);
                if node.b != NONE {
                    self.word(" as ");
                    self.node(node.b);
                }
            }
            Kind::ExportFrom => self.export_from(node),
            Kind::Export => {
                self.decorators(node.e, true);
                self.word("export");
                let is_decorated = self.is(node.a, Kind::Class) && self.get(node.a).e != NONE;
                if is_decorated {
                    self.doc.hard_line(false);
                } else {
                    self.word(" ");
                }
                self.node(node.a);
            }
            Kind::ExportDefault => {
                self.decorators(node.e, true);
                self.word("export default ");
                self.node(node.a);
            }
            Kind::ExportAssignment => {
                self.word("export = ");
                self.node(node.a);
                self.word(";");
            }
            Kind::ExportNamespace => {
                self.word("export as namespace ");
                self.node(node.a);
                self.word(";");
            }
            Kind::ImportEquals => {
                self.word(if node.has(flag::TYPE) {
                    "import type "
                } else {
                    "import "
                });
                self.node(node.a);
                self.word(" = ");
                self.node(node.b);
                self.word(";");
            }
            Kind::TypeAlias => self.type_alias(node),
            Kind::Interface => self.interface(node),
            Kind::Enum => self.enumeration(node),
            Kind::EnumMember => {
                let side = Side {
                    left: node.a,
                    operator: "=",
                    right: node.b,
                };
                self.assigned(node, side, |w| w.key(node.a, node.has(flag::COMPUTED)));
            }
            Kind::Module => self.module(node),
            _ => {}
        }
    }

    fn declare(&mut self, node: &Node) {
        if node.has(flag::DECLARE) {
            self.word("declare ");
        }
    }

    fn variables(&mut self, node: &Node) {
        self.declare(node);
        if node.has(flag::ASYNC) {
            self.word("await ");
        }
        self.node(node.b);
        self.word(" ");
        let has_several = self.get(node.a).next != NONE;
        let is_statement = node.has(flag::STATEMENT);
        let is_split = has_several
            && is_statement
            && self
                .tree
                .list(node.a)
                .any(|declarator| self.tree.get(declarator).c != NONE);
        self.group(Group::Fits, |w| {
            if is_split {
                w.doc.break_parent();
            }
            w.list(node.a, |w, item, child| {
                let is_first = item == node.a;
                if !is_first {
                    w.doc.indent(When::ALWAYS);
                    w.doc.line(true, When::ALWAYS);
                }
                let is_indented = is_first && has_several;
                if is_indented {
                    w.doc.indent(When::ALWAYS);
                }
                w.node(item);
                if child.next != NONE {
                    w.trailing(child.end, w.get(child.next).start);
                    w.word(",");
                }
                if !is_first || is_indented {
                    w.doc.dedent(When::ALWAYS);
                }
            });
        });
        if is_statement {
            self.semicolon(node);
        }
    }

    fn import(&mut self, node: &Node) {
        self.word("import ");
        if node.has(flag::TYPE) {
            self.word("type ");
        }
        if node.a != NONE {
            self.node(node.a);
            self.word(if node.b == NONE { " " } else { ", " });
        }
        if node.b != NONE {
            self.node(node.b);
            self.word(" ");
        }
        if node.a != NONE || node.b != NONE {
            self.word("from ");
        }
        self.source_and_attributes(node, node.c, node.d);
    }

    fn source_and_attributes(&mut self, node: &Node, source: u32, attributes: u32) {
        self.node(source);
        if attributes != NONE {
            self.word(if node.has(flag::ASSERTS) {
                " assert "
            } else {
                " with "
            });
            self.node(attributes);
        }
        self.word(";");
    }

    fn export_from(&mut self, node: &Node) {
        self.word("export ");
        if node.has(flag::TYPE) {
            self.word("type ");
        }
        self.node(node.a);
        if node.b == NONE {
            return self.word(";");
        }
        self.word(" from ");
        self.source_and_attributes(node, node.b, node.c);
    }

    fn specifiers(&mut self, node: &Node) {
        if node.a == NONE {
            return self.empty("{", "}", node.end);
        }
        let is_lone = self.get(node.a).next == NONE
            && !self.has_comment_in(node.start, node.end)
            && self
                .ancestor(0)
                .is_some_and(|(_, parent)| parent.kind != Kind::Import || parent.a == NONE);
        if is_lone {
            self.word("{ ");
            self.node(node.a);
            return self.word(" }");
        }
        let is_broken = node.has(flag::OPENED)
            && matches!(self.ancestor(0), Some((_, parent)) if parent.kind == Kind::ExportFrom && parent.b != NONE);
        self.group(
            if is_broken {
                Group::Broken
            } else {
                Group::Fits
            },
            |w| {
                w.word("{");
                w.doc.indent(When::ALWAYS);
                w.doc.line(true, When::ALWAYS);
                w.list(node.a, |w, item, child| {
                    w.node(item);
                    if child.next == NONE {
                        w.trailing_last(child.end, node.end - 1);
                        w.doc.word_when(",", When::BROKEN);
                        w.closing(node.end - 1);
                        return;
                    }
                    w.trailing(child.end, w.get(child.next).start);
                    w.word(",");
                    w.doc.line(true, When::ALWAYS);
                });
                w.doc.dedent(When::ALWAYS);
                w.doc.line(true, When::ALWAYS);
                w.word("}");
            },
        );
    }

    fn type_alias(&mut self, node: &Node) {
        self.declare(node);
        let side = Side {
            left: if node.b == NONE { node.a } else { node.b },
            operator: "=",
            right: node.c,
        };
        self.word("type ");
        self.assigned(node, side, |w| {
            w.node(node.a);
            w.node(node.b);
        });
        self.semicolon(node);
    }

    fn interface(&mut self, node: &Node) {
        self.declare(node);
        self.word("interface ");
        if node.c == NONE {
            self.node(node.a);
            self.node(node.b);
        } else {
            self.group(Group::Fits, |w| {
                w.node(node.a);
                let types = w.doc.next_id();
                w.node(node.b);
                w.indented(|w| {
                    if node.b == NONE {
                        w.doc.line(true, When::ALWAYS);
                    } else {
                        w.doc.line(true, When::group(types, FLAT));
                    }
                    w.word("extends ");
                    let has_several = w.get(node.c).next != NONE;
                    if has_several {
                        w.indented(|w| w.type_list(node.c));
                    } else {
                        w.type_list(node.c);
                    }
                });
            });
        }
        self.word(" ");
        self.node(node.d);
    }

    fn enumeration(&mut self, node: &Node) {
        self.declare(node);
        self.word(if node.has(flag::CONST) {
            "const enum "
        } else {
            "enum "
        });
        self.node(node.a);
        self.word(" ");
        let mut members = *node;
        members.a = node.b;
        self.members(&members, true, false, |w, _| w.word(","));
    }

    fn module(&mut self, node: &Node) {
        self.declare(node);
        self.node(node.c);
        if node.a != NONE {
            self.word(" ");
            self.node(node.a);
        }
        if node.b == NONE {
            return self.word(";");
        }
        self.word(" ");
        self.node(node.b);
    }
}
