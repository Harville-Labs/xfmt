use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node},
    },
    Writer,
};

const KEYWORD_TYPES: [&[u8]; 12] = [
    b"any",
    b"bigint",
    b"boolean",
    b"never",
    b"null",
    b"number",
    b"object",
    b"string",
    b"symbol",
    b"undefined",
    b"unknown",
    b"void",
];

impl Writer<'_> {
    pub(super) fn is_keyword_type(&self, id: u32) -> bool {
        KEYWORD_TYPES.contains(&self.text_of(id))
    }

    /// Whether a type opens a bracket itself, or is too short to need lines of its own.
    pub(super) fn hugs_type(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        match node.kind {
            Kind::ObjectType | Kind::MappedType => true,
            Kind::TypeName => node.b == NONE,
            Kind::Union => self.is_object_or_nothing(node),
            _ => false,
        }
    }

    /// Whether a union is one object or named type and otherwise only `null` or `void`.
    pub(super) fn is_object_or_nothing(&self, node: &Node) -> bool {
        let (mut objects, mut others, mut references) = (0, 0, 0);
        for id in self.tree.list(node.a) {
            match self.kind(id) {
                Some(Kind::ObjectType | Kind::MappedType) => objects += 1,
                _ if matches!(self.text_of(id), b"null" | b"void") => {}
                Some(Kind::TypeName) if !self.is_keyword_type(id) => references += 1,
                _ => others += 1,
            }
        }
        objects + references == 1 && others == 0 && !self.has_comment_between(node)
    }

    pub(super) fn union(&mut self, id: u32, node: &Node) {
        if self.is_object_or_nothing(node) {
            return self.list(node.a, |w, item, child| {
                w.node(item);
                if child.next != NONE {
                    w.word(" | ");
                }
            });
        }
        let parent = self.ancestor(0).map(|(_, parent)| parent);
        let parent_kind = parent.map(|parent| parent.kind);
        let has_wrapper =
            parent.is_some_and(|parent| self.type_needs_parentheses(id, node, &parent));
        let is_lone_argument = matches!(parent_kind, Some(Kind::TypeArguments | Kind::Tuple));
        let is_indented = !is_lone_argument
            && !matches!(parent_kind, Some(Kind::TypeAssertion))
            && !(parent_kind == Some(Kind::TypeAlias) && self.was_commented);
        let has_several = parent.is_some_and(|parent| self.get(parent.a).next != NONE);
        let is_wrapped_in_tuple = parent_kind == Some(Kind::Tuple) && has_several;
        self.group(Group::Fits, |w| {
            if is_wrapped_in_tuple {
                w.doc.indent(When::ALWAYS);
                w.doc.word_when("(", When::BROKEN);
                w.doc.line(false, When::ALWAYS);
                w.union_members(node);
                w.doc.dedent(When::ALWAYS);
                w.doc.line(false, When::ALWAYS);
                w.doc.word_when(")", When::BROKEN);
            } else if has_wrapper {
                w.indented(|w| {
                    w.doc.line(false, When::ALWAYS);
                    w.union_members(node);
                });
                w.doc.line(false, When::ALWAYS);
            } else if is_indented {
                w.indented(|w| {
                    w.doc.line(false, When::ALWAYS);
                    if parent_kind == Some(Kind::TypeAlias) {
                        w.group(Group::Fits, |w| w.union_members(node));
                    } else {
                        w.union_members(node);
                    }
                });
            } else {
                w.union_members(node);
            }
        });
    }

    fn union_members(&mut self, node: &Node) {
        self.list(node.a, |w, item, child| {
            if item == node.a {
                w.doc.word_when("| ", When::BROKEN);
            }
            w.indented(|w| w.node(item));
            if child.next != NONE {
                let next = w.get(child.next).start;
                w.trailing(child.end, next);
                w.doc.line(true, When::ALWAYS);
                if w.has_comment_before(next) {
                    w.leading_on_own_line(next);
                }
                w.word("| ");
            }
        });
    }

    pub(super) fn intersection(&mut self, node: &Node) {
        self.group(Group::Fits, |w| {
            let mut was_object = false;
            let mut is_indented = false;
            let mut index = 0;
            w.list(node.a, |w, item, child| {
                let is_object = matches!(child.kind, Kind::ObjectType | Kind::MappedType);
                if index == 0 {
                    w.node(item);
                } else if !was_object && !is_object {
                    w.word(" &");
                    w.indented(|w| {
                        w.doc.line(true, When::ALWAYS);
                        w.node(item);
                    });
                } else {
                    is_indented |= was_object != is_object && index > 1;
                    w.word(" & ");
                    if is_indented {
                        w.indented(|w| w.node(item));
                    } else {
                        w.node(item);
                    }
                }
                if child.next != NONE {
                    w.trailing(child.end, w.get(child.next).start);
                }
                was_object = is_object;
                index += 1;
            });
        });
    }
}
