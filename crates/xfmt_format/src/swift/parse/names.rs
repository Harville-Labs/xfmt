use super::{Node, Parsed, Parser};
use crate::swift::token::Kind;

impl Parser<'_> {
    pub(super) fn import(&mut self) -> Parsed {
        self.eat();
        if matches!(
            self.word(),
            "typealias"
                | "struct"
                | "class"
                | "enum"
                | "protocol"
                | "var"
                | "let"
                | "func"
                | "inout"
        ) {
            self.eat();
        }
        loop {
            if !(self.is_any(&[Kind::Identifier, Kind::Keyword]) || self.current.kind.is_operator())
            {
                return self.unexpected();
            }
            self.eat();
            if !self.take(Kind::Period) && !self.take(Kind::ColonColon) {
                return Ok(());
            }
        }
    }

    pub(super) fn operator_declaration(&mut self) -> Parsed {
        self.eat();
        let is_name = self.current.kind.is_operator()
            || self.is_any(&[
                Kind::Exclamation,
                Kind::PrefixAmpersand,
                Kind::PostfixQuestion,
                Kind::InfixQuestion,
                Kind::Equal,
                Kind::Arrow,
            ]);
        if !is_name {
            return self.unexpected();
        }
        self.eat_as(Kind::BinaryOperator);
        let mark = self.mark();
        if self.take(Kind::Colon) {
            self.expect(Kind::Identifier)?;
            while self.take(Kind::Comma) {
                self.expect(Kind::Identifier)?;
            }
            self.finish(Node::OperatorPrecedence, mark);
        }
        Ok(())
    }

    pub(super) fn precedence_group(&mut self) -> Parsed {
        self.eat();
        self.expect(Kind::Identifier)?;
        self.expect(Kind::LeftBrace)?;
        let list = self.mark();
        while !self.is(Kind::RightBrace) {
            let item = self.mark();
            let is_relation = matches!(self.word(), "higherThan" | "lowerThan");
            if !is_relation && !matches!(self.word(), "associativity" | "assignment") {
                return self.unexpected();
            }
            self.eat();
            self.expect(Kind::Colon)?;
            loop {
                let name = self.mark();
                if !self.is_any(&[Kind::Identifier, Kind::Keyword]) {
                    return self.unexpected();
                }
                self.eat();
                let goes_on = self.take(Kind::Comma);
                self.finish(Node::PrecedenceGroupName, name);
                if !goes_on {
                    break;
                }
            }
            self.finish(Node::PrecedenceGroupItem, item);
        }
        self.finish(Node::PrecedenceGroupList, list);
        self.expect(Kind::RightBrace)
    }
}
