use super::{Parsed, Parser};
use crate::go::{
    token::Kind,
    tree::{At, Id, List, Node},
};

impl Parser<'_> {
    pub(in crate::go) fn file(&mut self) -> Parsed<()> {
        self.expect(Kind::Package, "a Go file starts with `package`")?;
        self.expect(Kind::Name, "a name is missing here")?;
        self.end_statement()?;
        let mut allows_import = true;
        self.tree.declarations = self.collect(|parser| {
            allows_import &= parser.kind() == Kind::Import;
            let declaration = match parser.kind() {
                Kind::End => return Ok(false),
                Kind::Import if !allows_import => {
                    return Err(parser.fail("imports have to come first"));
                }
                Kind::Import | Kind::Const | Kind::Var | Kind::Type => parser.group()?,
                Kind::Func => parser.method()?,
                _ => return Err(parser.fail("a declaration is missing here")),
            };
            parser.scratch.nodes.push(declaration);
            Ok(true)
        })?;
        Ok(())
    }

    pub(super) fn group(&mut self) -> Parsed<Id> {
        let first = self.next();
        let keyword = self.kind_at(first);
        let Some(open) = self.accept(Kind::OpenParenthesis) else {
            let spec = self.spec(keyword)?;
            let specs = self.tree.list([spec].into_iter());
            let last = self.tree.last(spec);
            return Ok(self
                .tree
                .push(Node::Group { open: None, specs }, first, last));
        };
        let specs = self.collect(|parser| {
            if parser.kind() == Kind::CloseParenthesis {
                return Ok(false);
            }
            let spec = parser.spec(keyword)?;
            parser.scratch.nodes.push(spec);
            Ok(true)
        })?;
        self.next();
        let open = Some(open);
        let group = self.node(first, Node::Group { open, specs });
        self.end_statement()?;
        Ok(group)
    }

    fn spec(&mut self, keyword: Kind) -> Parsed<Id> {
        match keyword {
            Kind::Import => self.import(),
            Kind::Type => self.type_spec(),
            _ => self.values(keyword),
        }
    }

    fn import(&mut self) -> Parsed<Id> {
        let first = self.here();
        let name = self.accept(Kind::Name).or_else(|| self.accept(Kind::Dot));
        let path = self.expect(Kind::Text, "the path of a package is missing here")?;
        let is_remarked = self.end_statement()?;
        let import = Node::Import {
            name,
            path,
            is_remarked,
            moved: None,
        };
        Ok(self.tree.push(import, first, path))
    }

    fn values(&mut self, keyword: Kind) -> Parsed<Id> {
        let first = self.here();
        let names = self.collect(|parser| {
            let name = parser.name()?;
            parser.scratch.nodes.push(name);
            Ok(parser.accept(Kind::Comma).is_some())
        })?;
        let of = if keyword == Kind::Const {
            self.optional_type()?
        } else if self.kind() == Kind::Assign {
            None
        } else {
            Some(self.type_()?)
        };
        let values = if self.accept(Kind::Assign).is_some() {
            self.expressions()?
        } else {
            List::default()
        };
        let last = At::new(self.at - 1);
        let is_remarked = self.end_statement()?;
        let node = Node::Values {
            names,
            of,
            values,
            is_remarked,
        };
        Ok(self.tree.push(node, first, last))
    }

    fn type_spec(&mut self) -> Parsed<Id> {
        let first = self.expect(Kind::Name, "a name is missing here")?;
        let mut generics = None;
        let mut array = None;
        if let Some(open) = self.accept(Kind::OpenBracket) {
            if self.kind() == Kind::Name {
                match self.first_generic()? {
                    Generic::Parameter(name, of) => {
                        generics = Some(self.generics(open, Some((name, of)))?);
                    }
                    Generic::Length(length) => array = Some(self.array(open, Some(length))?),
                }
            } else {
                array = Some(self.array(open, None)?);
            }
        }
        let assign = if array.is_none() {
            self.accept(Kind::Assign)
        } else {
            None
        };
        let of = match array {
            Some(array) => array,
            None => self.type_()?,
        };
        let last = At::new(self.at - 1);
        let is_remarked = self.end_statement()?;
        let node = Node::Type {
            generics,
            assign,
            of,
            is_remarked,
        };
        Ok(self.tree.push(node, first, last))
    }

    /// Reads what stands behind `type T[`, which may be the length of an array or a parameter
    /// with a constraint. `P *C` reads as a product at first.
    fn first_generic(&mut self) -> Parsed<Generic> {
        let name = self.name()?;
        let mut length = name;
        if self.kind() != Kind::OpenBracket {
            length = self.bracketed(|parser| {
                let left = parser.primary(Some(name))?;
                parser.binary(Some(left), 1)
            })?;
        }
        let has_comma = self.kind() == Kind::Comma;
        if let Some((name, of)) = self.split_name(length, has_comma)
            && (of.is_some() || self.kind() != Kind::CloseBracket)
        {
            return Ok(Generic::Parameter(name, of));
        }
        Ok(Generic::Length(length))
    }

    /// Splits `P *C` into the name `P` and the constraint `*C`, if that is what it means.
    fn split_name(&mut self, id: Id, is_certain: bool) -> Option<(Id, Option<Id>)> {
        let is_element = |parser: &Self, id| parser.tree.is_type_element(id, parser.tokens);
        match self.tree.node(id) {
            Node::Name => Some((id, None)),
            Node::Binary {
                left,
                operator,
                right,
                ..
            } => match self.kind_at(operator) {
                Kind::Star => {
                    let is_name = self.tree.node(left) == Node::Name;
                    if !is_name || !is_certain && !is_element(self, right) {
                        return None;
                    }
                    let last = self.tree.last(right);
                    let star = self.tree.push(Node::Star(right), operator, last);
                    Some((left, Some(star)))
                }
                Kind::Or => {
                    let is_certain = is_certain || is_element(self, right);
                    let (name, of) = self.split_name(left, is_certain)?;
                    let of = self.binary_node(of?, operator, right);
                    Some((name, Some(of)))
                }
                _ => None,
            },
            Node::Call {
                function,
                open,
                arguments,
                ellipsis: None,
            } => {
                let &[argument] = self.tree.items(arguments) else {
                    return None;
                };
                let is_name = self.tree.node(function) == Node::Name;
                if !is_name || !is_certain && !is_element(self, argument) {
                    return None;
                }
                let last = self.tree.last(id);
                let of = self.tree.push(Node::Parentheses(argument), open, last);
                Some((function, Some(of)))
            }
            _ => None,
        }
    }

    fn method(&mut self) -> Parsed<Id> {
        let first = self.next();
        let receiver = if self.kind() == Kind::OpenParenthesis {
            Some(self.parameters(false)?)
        } else {
            None
        };
        let name = self.expect(Kind::Name, "a name is missing here")?;
        let generics = match self.accept(Kind::OpenBracket) {
            Some(open) => Some(self.generics(open, None)?),
            None => None,
        };
        let signature = self.generic_signature(Some(first), generics)?;
        let body = if self.kind() == Kind::OpenBrace {
            Some(self.block()?)
        } else {
            None
        };
        let method = Node::Method {
            receiver,
            name,
            signature,
            body,
        };
        let id = self.node(first, method);
        self.end_statement()?;
        Ok(id)
    }
}

enum Generic {
    Parameter(Id, Option<Id>),
    Length(Id),
}
