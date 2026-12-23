use super::{Parsed, Parser};
use crate::go::{
    token::Kind,
    tree::{At, Id, Node},
};

/// A parameter whose name or type may stand for the other until the whole list is read.
#[derive(Clone, Copy)]
pub(crate) struct Parameter {
    name: Option<Id>,
    of: Option<Id>,
}

impl Parser<'_> {
    pub(super) fn function_type(&mut self) -> Parsed<Id> {
        let first = self.next();
        self.signature(Some(first))
    }

    /// Reads parameters and results.
    pub(super) fn signature(&mut self, func: Option<At>) -> Parsed<Id> {
        self.generic_signature(func, None)
    }

    pub(super) fn generic_signature(
        &mut self,
        func: Option<At>,
        generics: Option<Id>,
    ) -> Parsed<Id> {
        let parameters = self.parameters(true)?;
        let results = if self.kind() == Kind::OpenParenthesis {
            Some(self.parameters(false)?)
        } else if let Some(of) = self.optional_type()? {
            let first = self.tree.first(of);
            let field = self.type_field(of);
            let fields = self.tree.list([field].into_iter());
            let has_brackets = false;
            Some(self.node(
                first,
                Node::Parameters {
                    fields,
                    has_brackets,
                },
            ))
        } else {
            None
        };
        let first = func.unwrap_or_else(|| self.tree.first(parameters));
        Ok(self.node(
            first,
            Node::Signature {
                generics,
                parameters,
                results,
            },
        ))
    }

    fn type_field(&mut self, of: Id) -> Id {
        let field = Node::Field {
            names: Default::default(),
            of,
            tag: None,
            is_remarked: false,
        };
        self.tree
            .push(field, self.tree.first(of), self.tree.last(of))
    }

    pub(super) fn parameters(&mut self, allows_variadic: bool) -> Parsed<Id> {
        let open = self.expect(Kind::OpenParenthesis, "`(` is missing here")?;
        self.parameter_list(open, None, Kind::CloseParenthesis, allows_variadic)
    }

    /// Reads type parameters behind their `[`, of which the first may already be read.
    pub(super) fn generics(&mut self, open: At, first: Option<(Id, Option<Id>)>) -> Parsed<Id> {
        let generics = self.parameter_list(open, first, Kind::CloseBracket, false)?;
        match self.tree.node(generics) {
            Node::Parameters { fields, .. } if fields.is_empty() => {
                Err(self.fail("a type parameter is missing here"))
            }
            _ => Ok(generics),
        }
    }

    fn parameter_list(
        &mut self,
        open: At,
        read: Option<(Id, Option<Id>)>,
        close: Kind,
        allows_variadic: bool,
    ) -> Parsed<Id> {
        let is_generic = close == Kind::CloseBracket;
        let start = self.scratch.parameters.len();
        let mut read = read;
        while read.is_some() || self.kind() != close {
            let parameter = match read.take() {
                Some((name, Some(of))) => Parameter {
                    name: Some(name),
                    of: Some(self.constraint(Some(of))?),
                },
                Some((name, None)) => self.parameter(Some(name), is_generic)?,
                None => self.parameter(None, is_generic)?,
            };
            self.scratch.parameters.push(parameter);
            if self.accept(Kind::Comma).is_none() {
                break;
            }
        }
        if self.kind() != close {
            return Err(self.fail("`,` or a closing bracket is missing here"));
        }
        self.name_parameters(start, is_generic)?;
        let fields = self.parameter_fields(start, allows_variadic)?;
        self.next();
        let has_brackets = true;
        Ok(self.node(
            open,
            Node::Parameters {
                fields,
                has_brackets,
            },
        ))
    }

    fn parameter(&mut self, name: Option<Id>, is_generic: bool) -> Parsed<Parameter> {
        if name.is_none() && self.kind() != Kind::Name {
            let of = match self.kind() {
                Kind::Ellipsis => self.variadic()?,
                Kind::Tilde if is_generic => self.constraint(None)?,
                _ => self.type_()?,
            };
            let of = Some(if is_generic {
                self.constraint(Some(of))?
            } else {
                of
            });
            return Ok(Parameter { name: None, of });
        }
        let name = match name {
            Some(name) => name,
            None => self.name()?,
        };
        let (is_named, of) = match self.kind() {
            Kind::Name
            | Kind::Star
            | Kind::Arrow
            | Kind::Func
            | Kind::Chan
            | Kind::Map
            | Kind::Struct
            | Kind::Interface
            | Kind::OpenParenthesis => (true, self.type_()?),
            Kind::OpenBracket => self.array_or_instance(name)?,
            Kind::Ellipsis => (true, self.variadic()?),
            Kind::Dot => {
                let name = self.qualified(name)?;
                (false, self.type_instance(name)?)
            }
            Kind::Tilde if is_generic => (true, self.constraint(None)?),
            Kind::Or if is_generic => (false, name),
            _ => {
                let name = Some(name);
                return Ok(Parameter { name, of: None });
            }
        };
        let of = if is_generic {
            self.constraint(Some(of))?
        } else {
            of
        };
        Ok(Parameter {
            name: is_named.then_some(name),
            of: Some(of),
        })
    }

    fn variadic(&mut self) -> Parsed<Id> {
        let first = self.next();
        let of = self.type_()?;
        Ok(self.node(first, Node::Ellipsis(Some(of))))
    }

    /// Decides which lone names are types, and gives `a` in `a, b int` its type.
    fn name_parameters(&mut self, start: usize, is_generic: bool) -> Parsed<()> {
        let list = &mut self.scratch.parameters[start..];
        let is_named = |parameter: &Parameter| parameter.name.is_some() && parameter.of.is_some();
        if !list.iter().any(is_named) {
            for parameter in &mut *list {
                parameter.of = parameter.of.or(parameter.name.take());
            }
            if is_generic && !list.is_empty() {
                return Err(self.fail("a type parameter needs a name and a constraint"));
            }
            return Ok(());
        }
        let mut of = None;
        for parameter in list.iter_mut().rev() {
            of = parameter.of.or(of);
            parameter.of = of;
            if parameter.name.is_none() || of.is_none() {
                return Err(self.fail("either all parameters have a name, or none does"));
            }
        }
        Ok(())
    }

    fn parameter_fields(
        &mut self,
        start: usize,
        allows_variadic: bool,
    ) -> Parsed<crate::go::tree::List> {
        let nodes = self.scratch.nodes.len();
        let count = self.scratch.parameters.len();
        let mut at = start;
        while at < count {
            let Parameter { name, of } = self.scratch.parameters[at];
            let Some(of) = of else { break };
            let names = self.scratch.nodes.len();
            let mut end = at + 1;
            if let Some(name) = name {
                self.scratch.nodes.push(name);
                while end < count && self.scratch.parameters[end].of == Some(of) {
                    self.scratch.nodes.extend(self.scratch.parameters[end].name);
                    end += 1;
                }
            }
            let is_variadic = matches!(self.tree.node(of), Node::Ellipsis(_));
            if is_variadic && (!allows_variadic || end < count || end > at + 1) {
                return Err(self.fail("only the last parameter can have `...`"));
            }
            let names = self.tree.list(self.scratch.nodes.drain(names..));
            let first = name.map_or(self.tree.first(of), |name| self.tree.first(name));
            let field = Node::Field {
                names,
                of,
                tag: None,
                is_remarked: false,
            };
            let field = self.tree.push(field, first, self.tree.last(of));
            self.scratch.nodes.push(field);
            at = end;
        }
        self.scratch.parameters.truncate(start);
        Ok(self.tree.list(self.scratch.nodes.drain(nodes..)))
    }
}
