use super::Stream;
use crate::swift::{
    item::{BLOCK, BreakKind, CLOSE, ELECTIVE, Item, OPEN, SOFT, SPACE},
    token::Kind,
    tree::{Id, NONE, Node},
};

const CONTINUE: Item = BreakKind::Continue.spaced();
const SAME: Item = BreakKind::Same.spaced();

impl Stream<'_> {
    pub(super) fn visit_declaration(&mut self, node: Id, kind: Node) {
        match kind {
            Node::TypeDecl => self.type_declaration(node),
            Node::MacroDecl => self.macro_declaration(node),
            Node::FunctionDecl => {
                let has_result = self
                    .child(node, Node::Signature)
                    .is_some_and(|signature| self.child(signature, Node::ReturnClause).is_some());
                let must_break = has_result || self.child(node, Node::CodeBlock).is_some();
                self.after_header(node, must_break, true);
                let name = self.punctuation(node, Kind::BinaryOperator);
                self.after(name, &[SPACE]);
                self.function_like(node);
            }
            Node::InitDecl => {
                let must_break = self.child(node, Node::CodeBlock).is_some();
                self.after_header(node, must_break, false);
                self.function_like(node);
            }
            Node::DeinitDecl => self.function_like(node),
            Node::SubscriptDecl => self.subscript(node),
            Node::EffectSpecifiers => self.effects(node),
            Node::AccessorList => {
                let tree = self.tree;
                let count = tree.children(node).len();
                for accessor in tree.nodes(node).take(count.saturating_sub(1)) {
                    let newlines = if self.child(accessor, Node::CodeBlock).is_some() {
                        SOFT
                    } else {
                        ELECTIVE
                    };
                    self.after(self.last(accessor), &[BreakKind::Same.with(1, newlines)]);
                }
            }
            Node::Accessor => {
                self.attributes(self.child(node, Node::AttributeList));
                self.braces(self.child(node, Node::CodeBlock), Node::CodeBlockItemList);
            }
            Node::VariableDecl => self.variable(node),
            Node::PatternBinding => self.binding(node),
            Node::EnumCaseDecl => self.enum_case(node),
            Node::ImportDecl => self.import(node),
            Node::TypeAliasDecl | Node::AssociatedTypeDecl => self.alias(node),
            Node::OperatorDecl => self.operator(node),
            Node::PrecedenceGroupDecl => self.precedence_group(node),
            Node::PrecedenceGroupItem => {
                let colon = self.punctuation(node, Kind::Colon);
                self.after(colon, &[BLOCK.spaced()]);
                self.after(self.last(node), &[CLOSE.with(1, SOFT)]);
            }
            Node::PrecedenceGroupName => {
                self.after(self.punctuation(node, Kind::Comma), &[SAME]);
            }
            Node::OperatorPrecedence => {
                let colon = self.punctuation(node, Kind::Colon);
                self.before(colon, &[SPACE]);
                self.after(colon, &[BLOCK.spaced(), OPEN]);
                let tree = self.tree;
                for comma in tree.direct_tokens(node) {
                    if tree.token_kind(comma) == Some(Kind::Comma) {
                        self.after(comma, &[SAME]);
                    }
                }
                self.after(self.last(node), &[CLOSE.tight(), Item::Close]);
            }
            Node::MacroExpansionDecl => {
                self.attributes(self.child(node, Node::AttributeList));
                self.call(node);
            }
            Node::EnumCaseElement => {
                self.after(self.punctuation(node, Kind::Comma), &[CONTINUE]);
                self.parameters(self.child(node, Node::EnumParameterClause), false);
                self.initial_value(node);
            }
            _ => self.visit_statement(node, kind),
        }
    }

    fn first_after_attributes(&self, node: Id) -> u32 {
        let modifiers = self
            .child(node, Node::ModifierList)
            .map_or(NONE, |list| self.first(list));
        if modifiers == NONE {
            self.keyword(node)
        } else {
            modifiers
        }
    }

    fn type_declaration(&mut self, node: Id) {
        let keyword = self.keyword(node);
        self.before(self.first(node), &[OPEN]);
        self.attributes(self.child(node, Node::AttributeList));
        self.before(self.first_after_attributes(node), &[OPEN]);
        self.after(keyword, &[CONTINUE]);
        let members = self.child(node, Node::MemberBlock);
        self.braces(members, Node::MemberList);
        let clause = self.child(node, Node::WhereClause);
        if let (Some(clause), Some(members)) = (clause, members) {
            self.before(self.first(clause), &[SAME, OPEN]);
            self.after(self.punctuation(members, Kind::LeftBrace), &[Item::Close]);
        }
        let end = if let Some(clause) = self.child(node, Node::InheritanceClause) {
            self.punctuation(clause, Kind::Colon)
        } else {
            let after = clause.or(members);
            after.map_or(NONE, |after| self.first(after) - 1)
        };
        self.after(end, &[Item::Close]);
        self.after(self.last(node), &[Item::Close]);
    }

    fn after_header(&mut self, node: Id, must_break: bool, has_name: bool) {
        let Some(signature) = self.child(node, Node::Signature) else {
            return;
        };
        let Some(parameters) = self.child(signature, Node::ParameterClause) else {
            return;
        };
        self.parameters(Some(parameters), must_break);
        self.before(self.first_after_attributes(node), &[OPEN]);
        if has_name {
            self.after(self.keyword(node), &[CONTINUE]);
        }
        self.after(self.header_end(node, parameters), &[Item::Close]);
    }

    fn header_end(&self, node: Id, parameters: Id) -> u32 {
        let is_plain = self.list_is_empty(parameters)
            && self.child(node, Node::GenericParameterClause).is_none();
        let kind = if is_plain {
            Kind::RightParen
        } else {
            Kind::LeftParen
        };
        self.punctuation(parameters, kind)
    }

    fn macro_declaration(&mut self, node: Id) {
        self.before(self.first(node), &[OPEN]);
        self.attributes(self.child(node, Node::AttributeList));
        let definition = self.child(node, Node::InitializerClause);
        let has_result = self
            .child(node, Node::Signature)
            .is_some_and(|signature| self.child(signature, Node::ReturnClause).is_some());
        self.after_header(node, has_result || definition.is_some(), true);
        if let Some(clause) = self.child(node, Node::WhereClause) {
            self.before(self.first(clause), &[SAME, OPEN]);
            self.after(self.last(clause), &[Item::Close]);
        }
        if let Some(definition) = definition {
            self.after(self.first(definition), &[OPEN]);
            self.after(self.last(definition), &[Item::Close]);
        }
        self.after(self.last(node), &[Item::Close]);
    }

    fn function_like(&mut self, node: Id) {
        self.before(self.first(node), &[OPEN]);
        self.attributes(self.child(node, Node::AttributeList));
        let body = self.child(node, Node::CodeBlock);
        self.braces(body, Node::CodeBlockItemList);
        if let Some(clause) = self.child(node, Node::WhereClause) {
            self.before(self.first(clause), &[SAME, OPEN]);
            let end = body.map_or(self.last(clause), |body| self.first(body));
            self.after(end, &[Item::Close]);
        }
        self.after(self.last(node), &[Item::Close]);
    }

    fn subscript(&mut self, node: Id) {
        self.before(self.first(node), &[OPEN]);
        let parameters = self.child(node, Node::ParameterClause);
        let modifiers = self
            .child(node, Node::ModifierList)
            .map_or(NONE, |list| self.first(list));
        if let Some(parameters) = parameters
            && modifiers != NONE
        {
            self.before(modifiers, &[OPEN]);
            self.after(self.header_end(node, parameters), &[Item::Close]);
        }
        self.attributes(self.child(node, Node::AttributeList));
        if let Some(clause) = self.child(node, Node::WhereClause) {
            self.before(self.first(clause), &[SAME, OPEN]);
            self.after(self.last(clause), &[Item::Close]);
        }
        if let Some(clause) = self.child(node, Node::ReturnClause) {
            self.before(self.first(clause), &[CONTINUE]);
        }
        self.accessor_block(self.child(node, Node::AccessorBlock));
        self.after(self.last(node), &[Item::Close]);
        self.parameters(parameters, true);
    }

    fn effects(&mut self, node: Id) {
        let first = self.keyword(node);
        let throws = self
            .child(node, Node::ThrowsClause)
            .map_or(NONE, |clause| self.first(clause));
        self.before(first, &[CONTINUE]);
        self.before(throws, &[CONTINUE]);
        if first != NONE && throws != NONE {
            self.before(first, &[OPEN]);
            self.after(throws, &[Item::Close]);
        }
    }
}
