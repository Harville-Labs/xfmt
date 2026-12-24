use super::{
    Flavor, Node, Parsed, Parser,
    look::{is_modifier, takes_detail},
    statements::Content,
};
use crate::swift::token::Kind;

pub(super) fn is_accessor(word: &str) -> bool {
    matches!(
        word,
        "get"
            | "set"
            | "didSet"
            | "willSet"
            | "unsafeAddress"
            | "addressWithOwner"
            | "addressWithNativeOwner"
            | "unsafeMutableAddress"
            | "mutableAddressWithOwner"
            | "mutableAddressWithNativeOwner"
            | "_read"
            | "read"
            | "_modify"
            | "modify"
            | "init"
            | "borrow"
            | "mutate"
    )
}

impl Parser<'_> {
    pub(super) fn members(&mut self) -> Parsed {
        let mark = self.mark();
        let mut needs_line = false;
        while !self.is_any(&[Kind::RightBrace, Kind::Eof]) && !self.current.kind.is_clause_end() {
            if needs_line && !self.current.starts_line {
                return self.unexpected();
            }
            let item = self.mark();
            needs_line = true;
            if self.is(Kind::PoundIf) && !self.starts_attribute() {
                self.conditional(Content::Members)?;
            } else if self.is(Kind::PoundSourceLocation) {
                self.source_location()?;
            } else {
                self.nested(|parser| parser.declaration(true))?;
                needs_line = !self.take(Kind::Semicolon);
            }
            self.finish(Node::MemberItem, item);
        }
        self.finish(Node::MemberList, mark);
        Ok(())
    }

    fn member_block(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::LeftBrace)?;
        self.members()?;
        self.expect(Kind::RightBrace)?;
        self.finish(Node::MemberBlock, mark);
        Ok(())
    }

    fn modifiers(&mut self) -> Parsed {
        let mark = self.mark();
        loop {
            let word = self.word();
            let is_class = word == "class" && {
                let next = self.after();
                next.is_word("override") || next.starts_declaration(false)
            };
            if !is_class && !is_modifier(word) {
                break;
            }
            let modifier = self.mark();
            self.eat();
            if takes_detail(word) && self.is(Kind::LeftParen) {
                self.eat();
                if !matches!(self.current.kind, Kind::Identifier | Kind::Keyword) {
                    return self.unexpected();
                }
                self.eat();
                self.expect(Kind::RightParen)?;
            }
            self.finish(Node::Modifier, modifier);
        }
        self.finish(Node::ModifierList, mark);
        Ok(())
    }

    pub(super) fn declaration(&mut self, is_member: bool) -> Parsed {
        let mark = self.mark();
        self.attributes()?;
        self.modifiers()?;
        let kind = match self.word() {
            "class" | "struct" | "enum" | "protocol" | "actor" | "extension" => {
                self.type_declaration()?;
                Node::TypeDecl
            }
            "func" => {
                self.function()?;
                Node::FunctionDecl
            }
            "init" => {
                self.eat();
                if self.is_any(&[
                    Kind::PostfixQuestion,
                    Kind::InfixQuestion,
                    Kind::Exclamation,
                ]) {
                    self.eat_as(if self.is(Kind::Exclamation) {
                        Kind::Exclamation
                    } else {
                        Kind::PostfixQuestion
                    });
                }
                self.generic_parameters_if_present()?;
                self.signature()?;
                self.where_clause()?;
                self.optional_block()?;
                Node::InitDecl
            }
            "deinit" => {
                self.eat();
                self.effects()?;
                self.optional_block()?;
                Node::DeinitDecl
            }
            "subscript" => {
                self.eat();
                self.generic_parameters_if_present()?;
                self.parameters()?;
                self.return_clause(true)?;
                self.where_clause()?;
                if self.is(Kind::LeftBrace) {
                    self.accessor_block()?;
                }
                Node::SubscriptDecl
            }
            "case" if is_member => {
                self.enum_case()?;
                Node::EnumCaseDecl
            }
            "import" => {
                self.import()?;
                Node::ImportDecl
            }
            "typealias" => {
                self.eat();
                self.expect(Kind::Identifier)?;
                self.generic_parameters_if_present()?;
                self.type_initializer()?;
                self.where_clause()?;
                Node::TypeAliasDecl
            }
            "associatedtype" => {
                self.eat();
                self.expect(Kind::Identifier)?;
                self.inheritance()?;
                if self.is(Kind::Equal) {
                    self.type_initializer()?;
                }
                self.where_clause()?;
                Node::AssociatedTypeDecl
            }
            "macro" => {
                self.eat();
                self.expect(Kind::Identifier)?;
                self.generic_parameters_if_present()?;
                self.signature()?;
                if self.is(Kind::Equal) {
                    self.initializer()?;
                }
                self.where_clause()?;
                Node::MacroDecl
            }
            "operator" => {
                self.operator_declaration()?;
                Node::OperatorDecl
            }
            "precedencegroup" => {
                self.precedence_group()?;
                Node::PrecedenceGroupDecl
            }
            "using" => {
                self.eat();
                if self.is(Kind::At) {
                    self.type_attribute()?;
                } else {
                    self.expect(Kind::Identifier)?;
                }
                Node::UsingDecl
            }
            _ if self.is(Kind::Pound) => {
                self.macro_call(Flavor::Basic)?;
                Node::MacroExpansionDecl
            }
            _ if self.starts_binding() => {
                self.eat();
                self.bindings()?;
                Node::VariableDecl
            }
            _ => return self.unexpected(),
        };
        self.finish(kind, mark);
        Ok(())
    }

    fn optional_block(&mut self) -> Parsed {
        if self.is(Kind::LeftBrace) {
            self.block()?;
        }
        Ok(())
    }

    fn type_declaration(&mut self) -> Parsed {
        let is_extension = self.is_word("extension");
        let is_protocol = self.is_word("protocol");
        self.eat();
        if is_extension {
            self.ty()?;
        } else {
            self.expect(Kind::Identifier)?;
            if is_protocol && self.has_prefix("<") {
                self.primary_associated_types()?;
            } else {
                self.generic_parameters_if_present()?;
            }
        }
        self.inheritance()?;
        self.where_clause()?;
        self.member_block()
    }

    fn primary_associated_types(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect_angle("<")?;
        while !self.has_prefix(">") {
            let name = self.mark();
            self.expect(Kind::Identifier)?;
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::GenericArgument, name);
            if !goes_on {
                break;
            }
        }
        self.expect_angle(">")?;
        self.finish(Node::PrimaryAssociatedTypeClause, mark);
        Ok(())
    }

    fn function(&mut self) -> Parsed {
        self.eat();
        let is_operator = self.current.kind.is_operator()
            || self.is_any(&[
                Kind::Exclamation,
                Kind::PrefixAmpersand,
                Kind::Equal,
                Kind::Arrow,
                Kind::PostfixQuestion,
                Kind::InfixQuestion,
            ]);
        if is_operator {
            let next = self.after();
            let text = self.text();
            let holds_angle = text.len() > 1
                && text.ends_with('<')
                && (next.is(Kind::Identifier) || next.is_word("let"));
            let length = text.len() - usize::from(holds_angle);
            self.eat_prefix(length as u32, Kind::BinaryOperator);
        } else if self.is_any(&[Kind::Identifier, Kind::Keyword]) {
            self.eat_as(Kind::Identifier);
        } else {
            return self.unexpected();
        }
        self.generic_parameters_if_present()?;
        self.signature()?;
        self.where_clause()?;
        self.optional_block()
    }

    fn enum_case(&mut self) -> Parsed {
        self.eat();
        let list = self.mark();
        loop {
            let element = self.mark();
            if !self.is_any(&[Kind::Identifier, Kind::Keyword]) {
                return self.unexpected();
            }
            self.eat_as(Kind::Identifier);
            if self.is(Kind::LeftParen) {
                self.enum_parameters()?;
            }
            if self.is(Kind::Equal) {
                self.initializer()?;
            }
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::EnumCaseElement, element);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::EnumCaseElementList, list);
        Ok(())
    }

    fn type_initializer(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::Equal)?;
        self.ty()?;
        self.finish(Node::TypeInitializerClause, mark);
        Ok(())
    }

    fn bindings(&mut self) -> Parsed {
        let list = self.mark();
        loop {
            let binding = self.mark();
            self.pattern()?;
            if self.is(Kind::Colon) {
                self.type_annotation()?;
            }
            let has_value = self.is(Kind::Equal);
            if has_value {
                self.initializer()?;
            }
            if self.is(Kind::LeftBrace)
                && (!has_value || !self.current.starts_line || self.starts_accessor_block())
            {
                self.accessor_block()?;
            }
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::PatternBinding, binding);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::PatternBindingList, list);
        Ok(())
    }

    fn starts_accessor(&self) -> bool {
        let mut look = self.at;
        look.skip_attributes();
        if matches!(
            look.word(),
            "__consuming" | "consuming" | "borrowing" | "mutating" | "nonmutating"
        ) {
            look.advance();
        }
        is_accessor(look.word())
    }

    fn accessor_block(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::LeftBrace)?;
        if self.starts_accessor() {
            let list = self.mark();
            while !self.is(Kind::RightBrace) {
                if !self.starts_accessor() {
                    return self.unexpected();
                }
                self.accessor()?;
            }
            self.finish(Node::AccessorList, list);
        } else {
            self.statements(false)?;
        }
        self.expect(Kind::RightBrace)?;
        self.finish(Node::AccessorBlock, mark);
        Ok(())
    }

    fn accessor(&mut self) -> Parsed {
        let mark = self.mark();
        self.attributes()?;
        let modifier = self.mark();
        if !is_accessor(self.word()) {
            self.eat();
            self.finish(Node::Modifier, modifier);
        }
        self.eat();
        let parameters = self.mark();
        if self.take(Kind::LeftParen) {
            self.expect(Kind::Identifier)?;
            self.expect(Kind::RightParen)?;
            self.finish(Node::AccessorParameters, parameters);
        }
        self.effects()?;
        self.optional_block()?;
        self.finish(Node::Accessor, mark);
        Ok(())
    }
}
