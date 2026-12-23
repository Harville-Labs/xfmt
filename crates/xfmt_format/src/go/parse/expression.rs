use super::{Parsed, Parser};
use crate::go::{
    token::Kind,
    tree::{At, Id, List, Mix, Node},
};

impl Parser<'_> {
    pub(super) fn expression(&mut self) -> Parsed<Id> {
        self.binary(None, 1)
    }

    pub(super) fn expressions(&mut self) -> Parsed<List> {
        self.collect(|parser| {
            let expression = parser.expression()?;
            parser.scratch.nodes.push(expression);
            Ok(parser.accept(Kind::Comma).is_some())
        })
    }

    /// Reads operators that bind at least as tightly as `least`.
    pub(super) fn binary(&mut self, left: Option<Id>, least: u8) -> Parsed<Id> {
        let mut left = match left {
            Some(left) => left,
            None => self.unary()?,
        };
        loop {
            let precedence = self.kind().precedence();
            if precedence < least {
                return Ok(left);
            }
            let operator = self.next();
            let right = self.binary(None, precedence + 1)?;
            left = self.binary_node(left, operator, right);
        }
    }

    pub(super) fn binary_node(&mut self, left: Id, operator: At, right: Id) -> Id {
        let mix = self.mix(left, self.kind_at(operator), right);
        let first = self.tree.first(left);
        let last = self.tree.last(right);
        let node = Node::Binary {
            left,
            operator,
            right,
            mix,
        };
        self.tree.push(node, first, last)
    }

    fn mix(&self, left: Id, operator: Kind, right: Id) -> Mix {
        let precedence = operator.precedence();
        let mut mix = Mix {
            has_sums: precedence == 4,
            has_products: precedence == 5,
            clash: 0,
        };
        for side in [left, right] {
            if let Node::Binary { mix: inner, .. } = self.tree.node(side) {
                mix.has_sums |= inner.has_sums;
                mix.has_products |= inner.has_products;
                mix.clash = mix.clash.max(inner.clash);
            }
        }
        let clash = match self.tree.node(right) {
            Node::Star(_) if operator == Kind::Slash => 5,
            Node::Unary(_) => match (operator, self.kind_at(self.tree.first(right))) {
                (Kind::And, Kind::And | Kind::Caret) => 5,
                (Kind::Plus, Kind::Plus) | (Kind::Minus, Kind::Minus) => 4,
                _ => 0,
            },
            _ => 0,
        };
        mix.clash = mix.clash.max(clash);
        mix
    }

    fn unary(&mut self) -> Parsed<Id> {
        self.enter()?;
        let first = self.here();
        let id = match self.kind() {
            Kind::Plus | Kind::Minus | Kind::Not | Kind::Caret | Kind::And | Kind::Tilde => {
                self.next();
                let value = self.unary()?;
                self.node(first, Node::Unary(value))
            }
            Kind::Arrow => {
                self.next();
                let value = self.unary()?;
                if let Node::Channel { .. } = self.tree.node(value) {
                    self.receive(first, value)?
                } else {
                    self.node(first, Node::Unary(value))
                }
            }
            Kind::Star => {
                self.next();
                let value = self.unary()?;
                self.node(first, Node::Star(value))
            }
            _ => self.primary(None)?,
        };
        self.leave();
        Ok(id)
    }

    /// Reads `<-chan T` as a type, since the arrow belongs to the `chan`. In `<-chan <-T` each
    /// arrow belongs to the `chan` behind it.
    fn receive(&mut self, arrow: At, channel: Id) -> Parsed<Id> {
        let (mut arrow, mut id) = (arrow, channel);
        while let Node::Channel {
            can_send,
            can_receive,
            arrow: own,
            value,
        } = self.tree.node(id)
        {
            if !can_send {
                return Err(self.fail("`chan` is missing after `<-`"));
            }
            let entry = &mut self.tree.entries[id.index()];
            entry.first = arrow;
            entry.node = Node::Channel {
                can_send: false,
                can_receive: true,
                arrow: Some(arrow),
                value,
            };
            match own {
                Some(own) if !can_receive => (arrow, id) = (own, value),
                _ => return Ok(channel),
            }
        }
        Err(self.fail("a channel type is missing here"))
    }

    pub(super) fn primary(&mut self, operand: Option<Id>) -> Parsed<Id> {
        let depth = self.depth;
        let mut target = match operand {
            Some(operand) => operand,
            None => self.operand()?,
        };
        let first = self.tree.first(target);
        loop {
            self.descend(1)?;
            let open = self.here();
            let node = match self.kind() {
                Kind::Dot => {
                    self.next();
                    self.selector(target)?
                }
                Kind::OpenBracket => {
                    self.next();
                    self.bracketed(|parser| parser.index(target, open))?
                }
                Kind::OpenParenthesis => {
                    self.next();
                    self.bracketed(|parser| parser.call(target, open))?
                }
                Kind::OpenBrace if self.takes_braces(target) => {
                    self.next();
                    self.bracketed(|parser| parser.composite(Some(target), open))?
                }
                _ => break,
            };
            target = self.node(first, node);
        }
        self.depth = depth;
        Ok(target)
    }

    /// Whether `{` behind this opens a composite literal and not a block.
    fn takes_braces(&self, target: Id) -> bool {
        match self.tree.node(target) {
            Node::Name | Node::Selector { .. } | Node::Index { .. } => !self.in_header,
            Node::Array { .. } | Node::Struct { .. } | Node::Map { .. } => true,
            _ => false,
        }
    }

    fn operand(&mut self) -> Parsed<Id> {
        let first = self.here();
        match self.kind() {
            Kind::Name => self.name(),
            Kind::Integer | Kind::Float | Kind::Imaginary | Kind::Character | Kind::Text => {
                self.next();
                Ok(self.node(first, Node::Literal))
            }
            Kind::OpenParenthesis => {
                self.next();
                let inner = self.bracketed(Self::expression)?;
                self.expect(Kind::CloseParenthesis, "`)` is missing here")?;
                Ok(self.node(first, Node::Parentheses(inner)))
            }
            Kind::Func => {
                let signature = self.function_type()?;
                if self.kind() != Kind::OpenBrace {
                    return Ok(signature);
                }
                let body = self.bracketed(Self::block)?;
                Ok(self.node(first, Node::Function { signature, body }))
            }
            _ => {
                let operand = self.optional_type()?;
                operand.ok_or_else(|| self.fail("a value is missing here"))
            }
        }
    }

    fn selector(&mut self, target: Id) -> Parsed<Node> {
        if let Some(name) = self.accept(Kind::Name) {
            return Ok(Node::Selector { target, name });
        }
        let open = self.expect(Kind::OpenParenthesis, "a name is missing after `.`")?;
        let asserted = if self.accept(Kind::Type).is_some() {
            None
        } else {
            Some(self.type_()?)
        };
        self.expect(Kind::CloseParenthesis, "`)` is missing here")?;
        Ok(Node::Assertion {
            target,
            open,
            asserted,
        })
    }

    fn index(&mut self, target: Id, open: At) -> Parsed<Node> {
        let mut parts = [None; 3];
        if self.kind() != Kind::Colon {
            parts[0] = Some(self.expression()?);
        }
        if self.kind() != Kind::Colon {
            let start = self.scratch.nodes.len();
            self.scratch.nodes.extend(parts[0]);
            while self.accept(Kind::Comma).is_some() && self.kind() != Kind::CloseBracket {
                let argument = self.type_()?;
                self.scratch.nodes.push(argument);
            }
            self.expect(Kind::CloseBracket, "`]` is missing here")?;
            let arguments = self.tree.list(self.scratch.nodes.drain(start..));
            return Ok(Node::Index {
                target,
                open,
                arguments,
            });
        }
        let mut colons = 0;
        while colons < 2 && self.accept(Kind::Colon).is_some() {
            colons += 1;
            if !matches!(self.kind(), Kind::Colon | Kind::CloseBracket) {
                parts[colons] = Some(self.expression()?);
            }
        }
        let [low, high, max] = parts;
        if colons == 2 && (high.is_none() || max.is_none()) {
            return Err(self.fail("a slice with two colons needs both its ends"));
        }
        self.expect(Kind::CloseBracket, "`]` is missing here")?;
        Ok(Node::Slice {
            target,
            open,
            low,
            high,
            max,
        })
    }

    fn call(&mut self, function: Id, open: At) -> Parsed<Node> {
        let mut ellipsis = None;
        let arguments = self.collect(|parser| {
            if parser.kind() == Kind::CloseParenthesis || ellipsis.is_some() {
                return Ok(false);
            }
            let argument = parser.expression()?;
            parser.scratch.nodes.push(argument);
            ellipsis = parser.accept(Kind::Ellipsis);
            Ok(parser.accept(Kind::Comma).is_some())
        })?;
        self.expect(Kind::CloseParenthesis, "`,` or `)` is missing here")?;
        Ok(Node::Call {
            function,
            open,
            arguments,
            ellipsis,
        })
    }

    /// Reads the elements of a composite literal behind its `{`.
    fn composite(&mut self, of: Option<Id>, open: At) -> Parsed<Node> {
        let elements = self.collect(|parser| {
            if parser.kind() == Kind::CloseBrace {
                return Ok(false);
            }
            let first = parser.here();
            let mut element = parser.element_value()?;
            if let Some(colon) = parser.accept(Kind::Colon) {
                let value = parser.element_value()?;
                let key = element;
                element = parser.node(first, Node::Pair { key, colon, value });
            }
            parser.scratch.nodes.push(element);
            Ok(parser.accept(Kind::Comma).is_some())
        })?;
        self.expect(Kind::CloseBrace, "`,` or `}` is missing here")?;
        Ok(Node::Composite { of, open, elements })
    }

    fn element_value(&mut self) -> Parsed<Id> {
        let Some(open) = self.accept(Kind::OpenBrace) else {
            return self.expression();
        };
        self.enter()?;
        let node = self.composite(None, open)?;
        self.leave();
        Ok(self.node(open, node))
    }
}
