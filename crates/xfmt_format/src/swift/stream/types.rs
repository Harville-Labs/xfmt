use super::Stream;
use crate::swift::{
    item::{BLOCK, BreakKind, CLOSE, IGNORED, Item, MAY_CLOSE, OPEN, SPACE},
    token::Kind,
    tree::{Id, NONE, Node},
};

const CONTINUE: Item = BreakKind::Continue.spaced();
const SAME: Item = BreakKind::Same.spaced();
const STAYS: Item = BreakKind::Continue.with(1, IGNORED);

impl Stream<'_> {
    pub(super) fn visit_type(&mut self, node: Id, kind: Node) {
        let (first, last) = (self.first(node), self.last(node));
        match kind {
            Node::GenericParameterClause
            | Node::PrimaryAssociatedTypeClause
            | Node::GenericArgumentClause
            | Node::TupleType => self.bracket(first, last),
            Node::InlineArrayType => {
                self.bracket(first, last);
                let separator = self.word(node, "of");
                self.before(separator, &[SPACE]);
                self.after(separator, &[CONTINUE]);
            }
            Node::GenericParameterList | Node::EnumParameterList => self.comma_region(node, false),
            Node::ParameterList => {
                if !self.tree.parent_is(node, Node::ClosureParameterClause) {
                    self.comma_region(node, false);
                }
            }
            Node::Parameter | Node::TupleTypeElement => {
                self.before(first, &[OPEN]);
                self.attributes(self.child(node, Node::AttributeList));
                self.after(self.word(node, "inout"), &[STAYS]);
                self.before(self.second_name(node), &[STAYS]);
                self.after(self.punctuation(node, Kind::Colon), &[CONTINUE]);
                self.end_element(node);
            }
            Node::GenericParameter => {
                self.before(first, &[OPEN]);
                let keyword = self.keyword(node);
                if self.tree.token_kind(keyword + 1) == Some(Kind::Identifier) {
                    self.after(keyword, &[CONTINUE]);
                }
                self.after(self.punctuation(node, Kind::Colon), &[CONTINUE]);
                self.end_element(node);
            }
            Node::GenericArgument | Node::Requirement => {
                self.before(first, &[OPEN]);
                self.end_element(node);
            }
            Node::SameTypeRequirement => {
                let equal = self.keyword(node);
                self.before(equal, &[CONTINUE]);
                self.after(equal, &[SPACE]);
            }
            Node::ConformanceRequirement | Node::DictionaryType => {
                self.after(self.punctuation(node, Kind::Colon), &[CONTINUE]);
            }
            Node::ReturnClause => self.result(node),
            Node::Signature => {
                if let Some(clause) = self.child(node, Node::ReturnClause) {
                    self.before(self.first(clause), &[CONTINUE]);
                }
            }
            Node::Modifier => {
                let gap = if self.text(first) == "async" {
                    SPACE
                } else {
                    CONTINUE
                };
                self.after(last, &[gap]);
            }
            Node::TypeAnnotation => {
                if let Some(ty) = self.tree.nodes(node).next() {
                    self.before(self.first(ty), &[OPEN]);
                    self.after(self.last(ty), &[Item::Close]);
                }
            }
            Node::TypeInitializerClause => {
                self.before(first, &[SPACE]);
                self.after(first, &[CONTINUE]);
            }
            Node::WhereClause => {
                self.after(first, &[BLOCK.spaced()]);
                self.after(last, &[CLOSE.tight()]);
                self.before(first + 1, &[OPEN]);
                self.after(last, &[Item::Close]);
            }
            Node::InheritanceClause => {
                self.before(first + 1, &[OPEN, BLOCK.spaced()]);
                self.after(last, &[CLOSE.tight(), Item::Close]);
            }
            Node::InheritedType => {
                self.after(self.punctuation(node, Kind::Comma), &[SAME]);
            }
            Node::MemberType => {
                let period = self.punctuation(node, Kind::Period);
                self.before(period, &[BreakKind::Continue.tight()]);
            }
            Node::CompositionElement => {
                let sign = self.keyword(node);
                self.before(sign, &[CONTINUE]);
                self.after(sign, &[SPACE]);
            }
            Node::SomeOrAnyType | Node::PackElementType => self.after(first, &[SPACE]),
            Node::PackExpansionType => self.after(first, &[CONTINUE]),
            Node::AttributedType => self.attributed(node),
            _ => self.visit_attribute(node, kind),
        }
    }

    fn end_element(&mut self, node: Id) {
        let comma = self.punctuation(node, Kind::Comma);
        if comma == NONE {
            self.after(self.last(node), &[Item::Close]);
        } else {
            self.after(comma, &[Item::Close, SAME]);
        }
    }

    fn second_name(&self, node: Id) -> u32 {
        let colon = self.punctuation(node, Kind::Colon);
        if colon == NONE {
            return NONE;
        }
        self.tree
            .direct_tokens(node)
            .take_while(|token| *token < colon)
            .filter(|token| self.text(*token) != "inout")
            .nth(1)
            .unwrap_or(NONE)
    }

    fn result(&mut self, node: Id) {
        let tree = self.tree;
        let arrow = self.first(node);
        let Some(ty) = tree.nodes(node).next_back() else {
            return;
        };
        if tree.parent_is(node, Node::FunctionType) {
            self.before(arrow, &[CONTINUE]);
            self.before(self.first(ty), &[CONTINUE]);
        } else {
            self.after(arrow, &[SPACE]);
        }
        if tree.is(ty, Node::MemberType) {
            self.before(self.first(ty), &[OPEN]);
            self.after(self.last(ty), &[Item::Close]);
        }
    }

    fn attributed(&mut self, node: Id) {
        self.before(self.first(node), &[OPEN]);
        let tree = self.tree;
        for part in tree.nodes(node) {
            match tree.kind(part) {
                Node::SpecifierList => {
                    for specifier in tree.nodes(part) {
                        self.after(self.last(specifier), &[STAYS]);
                    }
                }
                Node::AttributeList => self.attribute_list(Some(part), false, STAYS, false),
                _ => {}
            }
        }
        self.after(self.last(node), &[Item::Close]);
    }

    fn visit_attribute(&mut self, node: Id, kind: Node) {
        let (first, last) = (self.first(node), self.last(node));
        match kind {
            Node::Attribute => {
                self.before(first, &[OPEN]);
                let open = self.punctuation(node, Kind::LeftParen);
                if let Some(list) = self.child(node, Node::ArgumentList) {
                    self.arguments(list, open, last, false);
                } else if open != NONE {
                    self.bracket(open, last);
                }
                self.after(last, &[Item::Close]);
            }
            Node::AvailabilityList | Node::PlatformVersionList => self.break_between(node, SAME),
            Node::SelectorPieceList => self.break_between(node, BreakKind::Same.tight()),
            Node::OriginallyDefinedIn => {
                self.after(self.punctuation(node, Kind::Colon), &[SAME]);
                self.after(self.punctuation(node, Kind::Comma), &[SAME]);
            }
            Node::AvailabilityLabeled => {
                self.before(first, &[OPEN]);
                let string = self
                    .child(node, Node::StringLiteral)
                    .filter(|string| self.tree.has_token(*string, Kind::MultilineString));
                let colon = self.punctuation(node, Kind::Colon);
                if string.is_some() {
                    self.after(colon, &[BLOCK.with(1, IGNORED)]);
                    self.after(last, &[MAY_CLOSE.tight(), Item::Close]);
                } else {
                    self.after(colon, &[STAYS]);
                    self.after(last, &[Item::Close]);
                }
            }
            Node::PlatformVersion => {
                self.before(first, &[OPEN]);
                self.after(first, &[CONTINUE]);
                self.after(last, &[Item::Close]);
            }
            Node::BackDeployed => {
                if let Some(list) = self.child(node, Node::PlatformVersionList) {
                    self.before(self.first(list), &[BLOCK.spaced(), OPEN]);
                    self.after(self.last(list), &[CLOSE.tight(), Item::Close]);
                }
            }
            _ => {}
        }
    }
}
