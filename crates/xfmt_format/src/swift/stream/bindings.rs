use super::Stream;
use crate::swift::{
    item::{BLOCK, BreakKind, CLOSE, CONTINUATION, IGNORED, Item, OPEN, SPACE},
    token::Kind,
    tree::{Id, NONE, Node},
};

const CONTINUE: Item = BreakKind::Continue.spaced();
const SAME: Item = BreakKind::Same.spaced();

impl Stream<'_> {
    pub(super) fn initial_value(&mut self, node: Id) {
        if let Some(clause) = self.child(node, Node::InitializerClause)
            && let Some(value) = self.tree.nodes(clause).next()
        {
            self.value_after(self.first(clause), value);
        }
    }

    pub(super) fn variable(&mut self, node: Id) {
        self.attributes(self.child(node, Node::AttributeList));
        let keyword = self.keyword(node);
        let Some(bindings) = self.child(node, Node::PatternBindingList) else {
            return;
        };
        let tree = self.tree;
        if tree.children(bindings).len() == 1 {
            self.after(keyword, &[SPACE]);
            return;
        }
        self.after(keyword, &[BLOCK.spaced()]);
        for binding in tree.nodes(bindings) {
            self.before(self.first(binding), &[OPEN]);
            self.after(self.punctuation(binding, Kind::Comma), &[SAME]);
            self.after(self.last(binding), &[Item::Close]);
        }
        self.after(self.last(node), &[CLOSE.tight()]);
    }

    pub(super) fn binding(&mut self, node: Id) {
        let annotation = self.child(node, Node::TypeAnnotation);
        let mut end = NONE;
        if let Some(annotation) = annotation {
            self.after(self.first(annotation), &[CONTINUATION.with(1, IGNORED)]);
            end = self.last(annotation);
        }
        self.initial_value(node);
        if let Some(clause) = self.child(node, Node::InitializerClause) {
            end = self.last(clause);
            if let Some(value) = self.tree.nodes(clause).next()
                && self.is_compound(value)
                && self.leading_multiline_string(value).is_none()
            {
                self.before(self.first(value), &[OPEN]);
                self.after(end, &[Item::Close]);
            }
        }
        let block = self.child(node, Node::AccessorBlock);
        let comma = self.punctuation(node, Kind::Comma);
        if block.is_some() {
            self.accessor_block(block);
        } else if comma != NONE {
            end = comma;
            self.closes(comma, node);
        }
        if annotation.is_some() {
            self.after(end, &[CLOSE.tight()]);
        }
    }

    pub(super) fn enum_case(&mut self, node: Id) {
        self.before(self.first(node), &[OPEN]);
        self.attributes(self.child(node, Node::AttributeList));
        self.after(self.keyword(node), &[CONTINUE]);
        self.after(self.last(node), &[Item::Close]);
    }

    pub(super) fn import(&mut self, node: Id) {
        self.before(
            self.first(node),
            &[Item::DisableBreaking {
                allows_source: false,
            }],
        );
        self.attributes(self.child(node, Node::AttributeList));
        let keyword = self.keyword(node);
        self.after(keyword, &[SPACE]);
        let has_kind = matches!(
            self.text(keyword + 1),
            "typealias" | "struct" | "class" | "enum" | "protocol" | "var" | "let" | "func"
        );
        if has_kind {
            self.after(keyword + 1, &[SPACE]);
        }
        self.after(self.last(node), &[Item::EnableBreaking]);
    }

    pub(super) fn alias(&mut self, node: Id) {
        self.attributes(self.child(node, Node::AttributeList));
        self.after(self.keyword(node), &[CONTINUE]);
        if let Some(clause) = self.child(node, Node::WhereClause) {
            self.before(self.first(clause), &[SAME, OPEN]);
            self.after(self.last(node), &[Item::Close]);
        }
    }

    pub(super) fn operator(&mut self, node: Id) {
        self.after(self.keyword(node), &[CONTINUE]);
    }

    pub(super) fn precedence_group(&mut self, node: Id) {
        let keyword = self.keyword(node);
        self.after(keyword, &[CONTINUE]);
        self.after(keyword + 1, &[BreakKind::Reset.spaced()]);
        self.after(
            self.punctuation(node, Kind::LeftBrace),
            &[BLOCK.with(1, crate::swift::item::SOFT)],
        );
        self.before(self.punctuation(node, Kind::RightBrace), &[CLOSE.spaced()]);
    }
}
