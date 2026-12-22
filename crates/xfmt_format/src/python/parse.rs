use super::{
    node::{Links, NONE, Shape, Tree},
    precedence::Precedence,
    token::{Kind, Token},
};
use crate::Unformattable;

const MAX_DEPTH: usize = 400;

pub(super) type Parsed = Result<u32, Unformattable>;

/// Turns a unit's tokens into expression nodes without copying any text.
pub(crate) struct Parser<'a> {
    pub(crate) tokens: &'a [Token],
    pub(crate) tree: &'a mut Tree,
    pub(crate) at: usize,
    /// Accepts `pattern as name` anywhere an element can go, as in a `case` clause.
    pub(crate) in_pattern: bool,
    depth: usize,
}

impl<'a> Parser<'a> {
    pub(crate) fn new(tokens: &'a [Token], tree: &'a mut Tree, at: usize) -> Self {
        Self {
            tokens,
            tree,
            at,
            in_pattern: false,
            depth: 0,
        }
    }

    pub(crate) fn kind(&self) -> Kind {
        self.kind_at(self.at)
    }

    pub(crate) fn kind_at(&self, at: usize) -> Kind {
        self.tokens.get(at).map_or(Kind::End, |token| token.kind)
    }

    pub(crate) fn fail<T>(&self, reason: &'static str) -> Result<T, Unformattable> {
        let last = self.tokens.last().map_or(0, |token| token.end);
        let offset = self.tokens.get(self.at).map_or(last, |token| token.start);
        Err(Unformattable {
            offset: offset as usize,
            reason,
        })
    }

    pub(crate) fn expect(&mut self, kind: Kind) -> Result<usize, Unformattable> {
        if self.kind() != kind {
            return self.fail("this token does not fit the expression around it");
        }
        self.at += 1;
        Ok(self.at - 1)
    }

    pub(super) fn accept(&mut self, kind: Kind) -> bool {
        let found = self.kind() == kind;
        self.at += usize::from(found);
        found
    }

    pub(super) fn start(&self, id: u32) -> usize {
        let node = self.tree.get(id);
        if node.paren == NONE {
            node.first as usize
        } else {
            node.paren as usize
        }
    }

    pub(super) fn wrap(&mut self, shape: Shape, first: usize, child: u32) -> u32 {
        let id = self.tree.add(shape, first, self.at - 1);
        self.tree.node(id).child = child;
        id
    }

    /// Parses a right-hand side: a yield, or one expression, or a tuple without brackets.
    pub(crate) fn expressions(&mut self) -> Parsed {
        if self.kind() == Kind::Yield {
            return self.yielded();
        }
        let first = self.element()?;
        if self.kind() == Kind::Comma {
            self.bare(first)
        } else {
            Ok(first)
        }
    }

    pub(super) fn bare(&mut self, first: u32) -> Parsed {
        let mut links = Links::new();
        links.push(self.tree, first);
        while self.accept(Kind::Comma) {
            if !self.starts_expression() {
                break;
            }
            let next = self.element()?;
            links.push(self.tree, next);
        }
        let start = self.start(first);
        Ok(self.wrap(Shape::Bare, start, links.first))
    }

    fn starts_expression(&self) -> bool {
        matches!(
            self.kind(),
            Kind::Name
                | Kind::Number
                | Kind::String
                | Kind::Ellipsis
                | Kind::OpenParen
                | Kind::OpenBracket
                | Kind::OpenBrace
                | Kind::Star
                | Kind::DoubleStar
                | Kind::Minus
                | Kind::Plus
                | Kind::Tilde
                | Kind::Not
                | Kind::Lambda
                | Kind::Await
        )
    }

    pub(super) fn yielded(&mut self) -> Parsed {
        let first = self.expect(Kind::Yield)?;
        let from = self.accept(Kind::From);
        let child = if from || self.starts_expression() {
            self.expressions()?
        } else {
            NONE
        };
        Ok(self.wrap(Shape::Yield, first, child))
    }

    /// Parses an element of a collection or tuple, which may be starred or a walrus.
    pub(crate) fn element(&mut self) -> Parsed {
        let first = self.at;
        match self.kind() {
            Kind::Star => {
                self.at += 1;
                let child = self.binary(Precedence::BitwiseOr)?;
                Ok(self.wrap(Shape::Star, first, child))
            }
            Kind::DoubleStar => {
                self.at += 1;
                let child = self.binary(Precedence::BitwiseOr)?;
                Ok(self.wrap(Shape::DoubleStar, first, child))
            }
            _ => self.named(),
        }
    }

    pub(crate) fn named(&mut self) -> Parsed {
        let first = self.at;
        let target = self.test()?;
        if self.in_pattern && self.accept(Kind::As) {
            self.expect(Kind::Name)?;
            return Ok(self.wrap(Shape::Keyword, first, target));
        }
        if !self.accept(Kind::Walrus) {
            return Ok(target);
        }
        let value = self.test()?;
        self.tree.node(target).next = value;
        Ok(self.wrap(Shape::Walrus, first, target))
    }

    pub(crate) fn test(&mut self) -> Parsed {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.fail("this expression is nested too deeply");
        }
        let parsed = self.nested_test();
        self.depth -= 1;
        parsed
    }

    fn nested_test(&mut self) -> Parsed {
        if self.kind() == Kind::Lambda {
            return self.lambda();
        }
        let first = self.at;
        let body = self.binary(Precedence::Or)?;
        if self.in_pattern || !self.accept(Kind::If) {
            return Ok(body);
        }
        let condition = self.binary(Precedence::Or)?;
        self.expect(Kind::Else)?;
        let otherwise = self.test()?;
        self.tree.node(body).next = condition;
        self.tree.node(condition).next = otherwise;
        Ok(self.wrap(Shape::Conditional, first, body))
    }

    fn lambda(&mut self) -> Parsed {
        let first = self.expect(Kind::Lambda)?;
        let mut links = Links::new();
        while self.kind() != Kind::Colon {
            let parameter = self.parameter(false)?;
            links.push(self.tree, parameter);
            if !self.accept(Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::Colon)?;
        let body = self.test()?;
        links.push(self.tree, body);
        Ok(self.wrap(Shape::Lambda, first, links.first))
    }

    pub(crate) fn parameter(&mut self, annotated: bool) -> Parsed {
        let first = self.at;
        if self.accept(Kind::Slash) {
            return Ok(self.tree.add(Shape::Marker, first, first));
        }
        let star = self.accept(Kind::Star) || self.accept(Kind::DoubleStar);
        if star && self.kind() != Kind::Name {
            return Ok(self.tree.add(Shape::Marker, first, first));
        }
        self.expect(Kind::Name)?;
        let mut links = Links::new();
        if annotated && self.accept(Kind::Colon) {
            let annotation = self.element()?;
            links.push(self.tree, annotation);
        }
        if self.accept(Kind::Assign) {
            let default = self.test()?;
            links.push(self.tree, default);
        }
        Ok(self.wrap(Shape::Parameter, first, links.first))
    }

    pub(crate) fn binary(&mut self, lowest: Precedence) -> Parsed {
        let first = self.at;
        let operand = self.operand()?;
        let mut links = Links::new();
        links.push(self.tree, operand);
        let mut single = true;
        while let Some((precedence, length)) = self.operator()
            && precedence >= lowest
        {
            let operator = self
                .tree
                .add(Shape::Operator, self.at, self.at + length - 1);
            self.tree.node(operator).detail = self.kind();
            self.at += length;
            links.push(self.tree, operator);
            let operand = self.operand()?;
            links.push(self.tree, operand);
            single = false;
        }
        if single {
            return Ok(operand);
        }
        Ok(self.wrap(Shape::Binary, first, links.first))
    }

    fn operator(&self) -> Option<(Precedence, usize)> {
        let length = match (self.kind(), self.kind_at(self.at + 1)) {
            (Kind::Not, Kind::In) | (Kind::Is, Kind::Not) => 2,
            (Kind::Not, _) => return None,
            _ => 1,
        };
        Some((Precedence::of(self.kind())?, length))
    }

    fn operand(&mut self) -> Parsed {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.fail("this expression is nested too deeply");
        }
        let first = self.at;
        let parsed = match self.kind() {
            Kind::Not => {
                self.at += 1;
                let child = self.binary(Precedence::Compare)?;
                Ok(self.wrap(Shape::Not, first, child))
            }
            Kind::Minus | Kind::Plus | Kind::Tilde => {
                self.at += 1;
                let child = self.binary(Precedence::Power)?;
                Ok(self.wrap(Shape::Unary, first, child))
            }
            Kind::Await => {
                self.at += 1;
                let child = self.primary()?;
                Ok(self.wrap(Shape::Await, first, child))
            }
            _ => self.primary(),
        };
        self.depth -= 1;
        parsed
    }
}
