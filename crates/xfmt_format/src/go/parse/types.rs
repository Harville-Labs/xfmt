use super::{Parsed, Parser};
use crate::go::{
    token::Kind,
    tree::{At, Id, Node},
};

const TYPE: &str = "a type is missing here";

impl Parser<'_> {
    pub(super) fn type_(&mut self) -> Parsed<Id> {
        self.optional_type()?.ok_or_else(|| self.fail(TYPE))
    }

    pub(super) fn optional_type(&mut self) -> Parsed<Option<Id>> {
        self.enter()?;
        let first = self.here();
        let id = match self.kind() {
            Kind::Name => {
                let name = self.type_name()?;
                self.type_instance(name)?
            }
            Kind::OpenBracket => {
                self.next();
                self.array(first, None)?
            }
            Kind::Struct => self.structure()?,
            Kind::Star => {
                self.next();
                let base = self.type_()?;
                self.node(first, Node::Star(base))
            }
            Kind::Func => self.function_type()?,
            Kind::Interface => self.interface()?,
            Kind::Map => {
                self.next();
                self.expect(Kind::OpenBracket, "`[` is missing after `map`")?;
                let key = self.type_()?;
                self.expect(Kind::CloseBracket, "`]` is missing here")?;
                let value = self.type_()?;
                self.node(first, Node::Map { key, value })
            }
            Kind::Chan | Kind::Arrow => self.channel()?,
            Kind::OpenParenthesis => {
                self.next();
                let inner = self.type_()?;
                self.expect(Kind::CloseParenthesis, "`)` is missing here")?;
                self.node(first, Node::Parentheses(inner))
            }
            _ => {
                self.leave();
                return Ok(None);
            }
        };
        self.leave();
        Ok(Some(id))
    }

    pub(super) fn name(&mut self) -> Parsed<Id> {
        let at = self.expect(Kind::Name, "a name is missing here")?;
        Ok(self.node(at, Node::Name))
    }

    /// Reads a name with an optional package in front.
    pub(super) fn type_name(&mut self) -> Parsed<Id> {
        let name = self.name()?;
        self.qualified(name)
    }

    pub(super) fn qualified(&mut self, package: Id) -> Parsed<Id> {
        if self.accept(Kind::Dot).is_none() {
            return Ok(package);
        }
        let name = self.expect(Kind::Name, "a name is missing here")?;
        let first = self.tree.first(package);
        let target = package;
        Ok(self.node(first, Node::Selector { target, name }))
    }

    /// Reads the type arguments behind a type, if there are any.
    pub(super) fn type_instance(&mut self, target: Id) -> Parsed<Id> {
        let Some(open) = self.accept(Kind::OpenBracket) else {
            return Ok(target);
        };
        let arguments = self.collect(|parser| {
            if parser.kind() == Kind::CloseBracket {
                return Ok(false);
            }
            let argument = parser.type_()?;
            parser.scratch.nodes.push(argument);
            Ok(parser.accept(Kind::Comma).is_some())
        })?;
        if arguments.is_empty() {
            return Err(self.fail(TYPE));
        }
        self.expect(Kind::CloseBracket, "`]` is missing here")?;
        let first = self.tree.first(target);
        Ok(self.node(
            first,
            Node::Index {
                target,
                open,
                arguments,
            },
        ))
    }

    /// Reads the rest of an array or slice type behind its `[`.
    pub(super) fn array(&mut self, first: At, length: Option<Id>) -> Parsed<Id> {
        let length = match (length, self.kind()) {
            (Some(length), _) => Some(length),
            (None, Kind::CloseBracket) => None,
            (None, Kind::Ellipsis) => {
                let at = self.next();
                Some(self.node(at, Node::Ellipsis(None)))
            }
            (None, _) => Some(self.bracketed(Self::expression)?),
        };
        self.expect(Kind::CloseBracket, "`]` is missing here")?;
        let element = self.type_()?;
        Ok(self.node(first, Node::Array { length, element }))
    }

    fn channel(&mut self) -> Parsed<Id> {
        let first = self.next();
        let (can_send, can_receive, arrow) = if self.kind_at(first) == Kind::Chan {
            let arrow = self.accept(Kind::Arrow);
            (true, arrow.is_none(), arrow)
        } else {
            self.expect(Kind::Chan, "`chan` is missing after `<-`")?;
            (false, true, Some(first))
        };
        let value = self.type_()?;
        Ok(self.node(
            first,
            Node::Channel {
                can_send,
                can_receive,
                arrow,
                value,
            },
        ))
    }

    fn structure(&mut self) -> Parsed<Id> {
        let first = self.next();
        let open = self.expect(Kind::OpenBrace, "`{` is missing after `struct`")?;
        let fields = self.collect(|parser| {
            if parser.accept(Kind::CloseBrace).is_some() {
                return Ok(false);
            }
            let field = parser.field()?;
            parser.scratch.nodes.push(field);
            Ok(true)
        })?;
        Ok(self.node(first, Node::Struct { open, fields }))
    }

    fn field(&mut self) -> Parsed<Id> {
        let first = self.here();
        let start = self.scratch.nodes.len();
        let of = match self.kind() {
            Kind::Name => {
                let name = self.name()?;
                match self.kind() {
                    Kind::Dot => {
                        let name = self.qualified(name)?;
                        self.type_instance(name)?
                    }
                    Kind::Text | Kind::Semicolon | Kind::Newline | Kind::CloseBrace => name,
                    Kind::OpenBracket => {
                        let (is_named, of) = self.array_or_instance(name)?;
                        if is_named {
                            self.scratch.nodes.push(name);
                        }
                        of
                    }
                    _ => {
                        self.scratch.nodes.push(name);
                        while self.accept(Kind::Comma).is_some() {
                            let name = self.name()?;
                            self.scratch.nodes.push(name);
                        }
                        self.type_()?
                    }
                }
            }
            Kind::Star => {
                self.next();
                let name = self.type_name()?;
                let base = self.type_instance(name)?;
                self.node(first, Node::Star(base))
            }
            _ => return Err(self.fail("a field is missing here")),
        };
        let names = self.tree.list(self.scratch.nodes.drain(start..));
        let tag = self.accept(Kind::Text);
        let last = At::new(self.at - 1);
        let is_remarked = self.end_statement()?;
        let field = Node::Field {
            names,
            of,
            tag,
            is_remarked,
        };
        Ok(self.tree.push(field, first, last))
    }

    /// Reads `[P]E` or `[P1, P2]` behind a name, and returns whether the name is that of a field
    /// or parameter rather than part of the type.
    pub(super) fn array_or_instance(&mut self, name: Id) -> Parsed<(bool, Id)> {
        let open = self.next();
        if self.kind() == Kind::CloseBracket {
            return Ok((true, self.array(open, None)?));
        }
        let mut ends_in_comma = false;
        let arguments = self.bracketed(|parser| {
            parser.collect(|parser| {
                let argument = parser.expression()?;
                parser.scratch.nodes.push(argument);
                let has_comma = parser.accept(Kind::Comma).is_some();
                ends_in_comma = has_comma && parser.kind() == Kind::CloseBracket;
                Ok(has_comma && !ends_in_comma)
            })
        })?;
        self.expect(Kind::CloseBracket, "`]` is missing here")?;
        let close = At::new(self.at - 1);
        if let &[length] = self.tree.items(arguments)
            && !ends_in_comma
            && let Some(element) = self.optional_type()?
        {
            let length = Some(length);
            return Ok((true, self.node(open, Node::Array { length, element })));
        }
        let instance = Node::Index {
            target: name,
            open,
            arguments,
        };
        let first = self.tree.first(name);
        Ok((false, self.tree.push(instance, first, close)))
    }

    fn interface(&mut self) -> Parsed<Id> {
        let first = self.next();
        let open = self.expect(Kind::OpenBrace, "`{` is missing after `interface`")?;
        let fields = self.collect(|parser| {
            if parser.accept(Kind::CloseBrace).is_some() {
                return Ok(false);
            }
            let field = parser.element()?;
            parser.scratch.nodes.push(field);
            Ok(true)
        })?;
        Ok(self.node(first, Node::Interface { open, fields }))
    }

    /// Reads a method or an embedded type of an interface.
    fn element(&mut self) -> Parsed<Id> {
        let first = self.here();
        let start = self.scratch.nodes.len();
        let is_method =
            self.kind() == Kind::Name && self.tokens[self.at + 1].kind == Kind::OpenParenthesis;
        let of = if is_method {
            let name = self.name()?;
            self.scratch.nodes.push(name);
            self.signature(None)?
        } else {
            self.constraint(None)?
        };
        let names = self.tree.list(self.scratch.nodes.drain(start..));
        let last = At::new(self.at - 1);
        let is_remarked = self.end_statement()?;
        let field = Node::Field {
            names,
            of,
            tag: None,
            is_remarked,
        };
        Ok(self.tree.push(field, first, last))
    }

    /// Reads terms with `|` between them, of which the first may already be read.
    pub(super) fn constraint(&mut self, first: Option<Id>) -> Parsed<Id> {
        let mut left = match first {
            Some(first) => first,
            None => self.term()?,
        };
        while let Some(operator) = self.accept(Kind::Or) {
            let right = self.term()?;
            left = self.binary_node(left, operator, right);
        }
        Ok(left)
    }

    fn term(&mut self) -> Parsed<Id> {
        let Some(tilde) = self.accept(Kind::Tilde) else {
            return self.type_();
        };
        let of = self.type_()?;
        Ok(self.node(tilde, Node::Unary(of)))
    }
}
