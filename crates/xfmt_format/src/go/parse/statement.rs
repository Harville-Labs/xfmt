use super::{Parsed, Parser};
use crate::go::{
    token::Kind,
    tree::{At, Id, List, Node},
};

/// A statement without a body, or the head of a `for` with `range`.
enum Simple {
    Statement(Id),
    Range {
        left: List,
        operator: At,
        subject: Id,
    },
}

impl Parser<'_> {
    pub(super) fn block(&mut self) -> Parsed<Id> {
        let open = self.expect(Kind::OpenBrace, "`{` is missing here")?;
        let in_header = std::mem::replace(&mut self.in_header, false);
        let list = self.statements()?;
        self.in_header = in_header;
        self.expect(Kind::CloseBrace, "`}` is missing here")?;
        Ok(self.node(open, Node::Block(list)))
    }

    fn statements(&mut self) -> Parsed<List> {
        self.collect(|parser| {
            if matches!(
                parser.kind(),
                Kind::Case | Kind::Default | Kind::CloseBrace | Kind::End
            ) {
                return Ok(false);
            }
            let statement = parser.statement()?;
            parser.scratch.nodes.push(statement);
            Ok(true)
        })
    }

    fn statement(&mut self) -> Parsed<Id> {
        self.enter()?;
        let first = self.here();
        let id = match self.kind() {
            Kind::Const | Kind::Type | Kind::Var => {
                let group = self.group()?;
                self.tree
                    .push(Node::Declaration(group), first, self.tree.last(group))
            }
            Kind::Go | Kind::Defer => {
                self.next();
                let call = self.expression()?;
                if !matches!(self.tree.node(call), Node::Call { .. }) {
                    return Err(self.fail("`go` and `defer` need a function call"));
                }
                let node = if self.kind_at(first) == Kind::Go {
                    Node::Go(call)
                } else {
                    Node::Defer(call)
                };
                self.finish(first, node)?
            }
            Kind::Return => {
                self.next();
                let is_bare = self.kind().is_semicolon() || self.kind() == Kind::CloseBrace;
                let values = if is_bare {
                    List::default()
                } else {
                    self.expressions()?
                };
                self.finish(first, Node::Return(values))?
            }
            Kind::Break | Kind::Continue | Kind::Goto | Kind::Fallthrough => {
                self.next();
                let label = match self.kind_at(first) {
                    Kind::Fallthrough => None,
                    Kind::Goto => Some(self.expect(Kind::Name, "a label is missing here")?),
                    _ => self.accept(Kind::Name),
                };
                self.finish(first, Node::Branch(label))?
            }
            Kind::OpenBrace => {
                let block = self.block()?;
                self.end_statement()?;
                block
            }
            Kind::If => {
                let statement = self.if_()?;
                self.end_statement()?;
                statement
            }
            Kind::Switch => self.switch()?,
            Kind::Select => self.select()?,
            Kind::For => self.for_()?,
            Kind::Semicolon | Kind::Newline => {
                let is_implicit = self.kind() == Kind::Newline;
                self.next();
                self.node(first, Node::Empty { is_implicit })
            }
            Kind::CloseBrace => {
                let is_implicit = true;
                self.tree.push(Node::Empty { is_implicit }, first, first)
            }
            _ => self.simple_statement()?,
        };
        self.leave();
        Ok(id)
    }

    /// Adds a statement that ends here.
    fn finish(&mut self, first: At, node: Node) -> Parsed<Id> {
        let id = self.node(first, node);
        self.end_statement()?;
        Ok(id)
    }

    fn simple_statement(&mut self) -> Parsed<Id> {
        let is_label = self.kind() == Kind::Name && self.tokens[self.at + 1].kind == Kind::Colon;
        if is_label {
            let first = self.next();
            let colon = self.next();
            let statement = self.statement()?;
            let last = self.tree.last(statement);
            return Ok(self
                .tree
                .push(Node::Labeled { colon, statement }, first, last));
        }
        let statement = self.simple()?;
        self.end_statement()?;
        Ok(statement)
    }

    fn simple(&mut self) -> Parsed<Id> {
        match self.simple_or_range()? {
            Simple::Statement(id) => Ok(id),
            Simple::Range { .. } => Err(self.fail("`range` can only stand in a `for`")),
        }
    }

    fn simple_or_range(&mut self) -> Parsed<Simple> {
        let first = self.here();
        let left = self.expressions()?;
        let operator = self.here();
        let kind = self.kind();
        if matches!(kind, Kind::Define | Kind::Assign | Kind::AssignWith) {
            self.next();
            if self.accept(Kind::Range).is_some() {
                let subject = self.expression()?;
                return Ok(Simple::Range {
                    left,
                    operator,
                    subject,
                });
            }
            let right = self.expressions()?;
            let node = Node::Assign {
                left,
                operator,
                right,
            };
            return Ok(Simple::Statement(self.node(first, node)));
        }
        let &[target] = self.tree.items(left) else {
            return Err(self.fail("an assignment is missing here"));
        };
        let node = match kind {
            Kind::Arrow => {
                self.next();
                let value = self.expression()?;
                Node::Send {
                    channel: target,
                    arrow: operator,
                    value,
                }
            }
            Kind::Increment | Kind::Decrement => {
                self.next();
                Node::Step { target, operator }
            }
            _ => Node::Expression(target),
        };
        Ok(Simple::Statement(self.node(first, node)))
    }

    /// Reads what stands before the body of a statement, where `{` opens that body.
    fn header<T>(&mut self, read: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        let in_header = std::mem::replace(&mut self.in_header, true);
        let result = read(self);
        self.in_header = in_header;
        result
    }

    fn as_expression(&self, statement: Id) -> Parsed<Id> {
        match self.tree.node(statement) {
            Node::Expression(expression) => Ok(expression),
            _ => Err(self.fail("a value is missing before this")),
        }
    }

    fn if_(&mut self) -> Parsed<Id> {
        self.enter()?;
        let first = self.next();
        let (setup, condition) = self.header(|parser| {
            let mut setup = None;
            if parser.kind() != Kind::Semicolon {
                let statement = parser.simple()?;
                if parser.kind() == Kind::OpenBrace {
                    return Ok((None, parser.as_expression(statement)?));
                }
                setup = Some(statement);
            }
            parser.expect(Kind::Semicolon, "`{` is missing here")?;
            let condition = parser.simple()?;
            Ok((setup, parser.as_expression(condition)?))
        })?;
        let body = self.block()?;
        let otherwise = match self.accept(Kind::Else) {
            Some(_) if self.kind() == Kind::If => Some(self.if_()?),
            Some(_) => Some(self.block()?),
            None => None,
        };
        self.leave();
        Ok(self.node(
            first,
            Node::If {
                setup,
                condition,
                body,
                otherwise,
            },
        ))
    }

    /// Reads the branches of a `switch` or `select` with their braces.
    fn branches(&mut self, read: fn(&mut Self) -> Parsed<Node>) -> Parsed<Id> {
        let open = self.expect(Kind::OpenBrace, "`{` is missing here")?;
        let list = self.collect(|parser| {
            if !matches!(parser.kind(), Kind::Case | Kind::Default) {
                return Ok(false);
            }
            let first = parser.here();
            let node = read(parser)?;
            let branch = parser.node(first, node);
            parser.scratch.nodes.push(branch);
            Ok(true)
        })?;
        self.expect(Kind::CloseBrace, "`case` or `}` is missing here")?;
        Ok(self.node(open, Node::Block(list)))
    }

    fn case(&mut self) -> Parsed<Node> {
        let first = self.next();
        let values = if self.kind_at(first) == Kind::Case {
            self.expressions()?
        } else {
            List::default()
        };
        let colon = self.expect(Kind::Colon, "`:` is missing here")?;
        let body = self.statements()?;
        Ok(Node::Case {
            values,
            colon,
            body,
        })
    }

    fn communication(&mut self) -> Parsed<Node> {
        let first = self.next();
        let statement = if self.kind_at(first) == Kind::Case {
            Some(self.simple()?)
        } else {
            None
        };
        let colon = self.expect(Kind::Colon, "`:` is missing here")?;
        let body = self.statements()?;
        Ok(Node::Communication {
            statement,
            colon,
            body,
        })
    }

    fn switch(&mut self) -> Parsed<Id> {
        let first = self.next();
        let (setup, subject) = self.header(|parser| {
            let mut subject = None;
            if !matches!(parser.kind(), Kind::OpenBrace | Kind::Semicolon) {
                subject = Some(parser.simple()?);
            }
            if parser.accept(Kind::Semicolon).is_none() {
                return Ok((None, subject));
            }
            let setup = subject.take();
            if parser.kind() != Kind::OpenBrace {
                subject = Some(parser.simple()?);
            }
            Ok((setup, subject))
        })?;
        let guard = subject.filter(|&subject| self.is_type_guard(subject));
        let tag = match (guard, subject) {
            (None, Some(subject)) => Some(self.as_expression(subject)?),
            _ => None,
        };
        let body = self.branches(Self::case)?;
        let node = match guard {
            Some(guard) => Node::TypeSwitch { setup, guard, body },
            None => Node::Switch { setup, tag, body },
        };
        self.finish(first, node)
    }

    /// Whether this is `x.(type)` or `v := x.(type)`.
    fn is_type_guard(&self, statement: Id) -> bool {
        let value = match self.tree.node(statement) {
            Node::Expression(value) => value,
            Node::Assign {
                left,
                operator,
                right,
            } if left.len() == 1 && self.kind_at(operator) == Kind::Define => {
                match self.tree.items(right) {
                    &[value] => value,
                    _ => return false,
                }
            }
            _ => return false,
        };
        matches!(
            self.tree.node(value),
            Node::Assertion { asserted: None, .. }
        )
    }

    fn select(&mut self) -> Parsed<Id> {
        let first = self.next();
        let body = self.branches(Self::communication)?;
        self.finish(first, Node::Select(body))
    }

    fn for_(&mut self) -> Parsed<Id> {
        let first = self.next();
        let head = self.header(Self::for_header)?;
        let body = self.block()?;
        let node = match head {
            Head::Loop {
                setup,
                condition,
                step,
            } => Node::For {
                setup,
                condition,
                step,
                body,
            },
            Head::Range {
                key,
                value,
                operator,
                subject,
            } => Node::Range {
                key,
                value,
                operator,
                subject,
                body,
            },
        };
        self.finish(first, node)
    }

    fn for_header(&mut self) -> Parsed<Head> {
        let mut head = [None; 3];
        if self.kind() == Kind::OpenBrace {
            return Ok(Head::from(head));
        }
        if self.accept(Kind::Range).is_some() {
            return Ok(Head::Range {
                key: None,
                value: None,
                operator: None,
                subject: self.expression()?,
            });
        }
        if self.kind() != Kind::Semicolon {
            match self.simple_or_range()? {
                Simple::Statement(id) if self.kind() == Kind::OpenBrace => {
                    head[1] = Some(self.as_expression(id)?);
                    return Ok(Head::from(head));
                }
                Simple::Statement(id) => head[0] = Some(id),
                Simple::Range {
                    left,
                    operator,
                    subject,
                } => {
                    let (key, value) = match *self.tree.items(left) {
                        [key] => (Some(key), None),
                        [key, value] => (Some(key), Some(value)),
                        _ => return Err(self.fail("`range` gives at most two values")),
                    };
                    let operator = Some(operator);
                    return Ok(Head::Range {
                        key,
                        value,
                        operator,
                        subject,
                    });
                }
            }
        }
        self.expect(Kind::Semicolon, "`{` is missing here")?;
        if self.kind() != Kind::Semicolon {
            let condition = self.simple()?;
            head[1] = Some(self.as_expression(condition)?);
        }
        if !self.kind().is_semicolon() {
            return Err(self.fail("`;` is missing here"));
        }
        self.next();
        if self.kind() != Kind::OpenBrace {
            head[2] = Some(self.simple()?);
        }
        Ok(Head::from(head))
    }
}

enum Head {
    Loop {
        setup: Option<Id>,
        condition: Option<Id>,
        step: Option<Id>,
    },
    Range {
        key: Option<Id>,
        value: Option<Id>,
        operator: Option<At>,
        subject: Id,
    },
}

impl From<[Option<Id>; 3]> for Head {
    fn from([setup, condition, step]: [Option<Id>; 3]) -> Self {
        Self::Loop {
            setup,
            condition,
            step,
        }
    }
}
