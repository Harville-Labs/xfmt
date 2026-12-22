use super::{
    node::{Links, NONE, Shape, Tree},
    token::{Kind, Token},
};
use crate::Unformattable;

const MAX_DEPTH: usize = 400;

type Parsed = Result<u32, Unformattable>;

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

    fn accept(&mut self, kind: Kind) -> bool {
        let found = self.kind() == kind;
        self.at += usize::from(found);
        found
    }

    fn start(&self, id: u32) -> usize {
        let node = self.tree.get(id);
        if node.paren == NONE {
            node.first as usize
        } else {
            node.paren as usize
        }
    }

    fn wrap(&mut self, shape: Shape, first: usize, child: u32) -> u32 {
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

    fn bare(&mut self, first: u32) -> Parsed {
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

    fn yielded(&mut self) -> Parsed {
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

    fn primary(&mut self) -> Parsed {
        let first = self.at;
        let mut value = self.atom()?;
        loop {
            match self.kind() {
                Kind::Dot => {
                    self.at += 1;
                    self.expect(Kind::Name)?;
                    value = self.wrap(Shape::Attribute, first, value);
                }
                Kind::OpenParen => {
                    let arguments = self.arguments()?;
                    self.tree.node(value).next = arguments;
                    value = self.wrap(Shape::Call, first, value);
                }
                Kind::OpenBracket => {
                    self.at += 1;
                    let index = self.index()?;
                    self.expect(Kind::CloseBracket)?;
                    self.tree.node(value).next = index;
                    value = self.wrap(Shape::Subscript, first, value);
                }
                _ => return Ok(value),
            }
        }
    }

    /// Parses bracketed call arguments and returns the first one, or `NONE`.
    pub(crate) fn arguments(&mut self) -> Parsed {
        self.expect(Kind::OpenParen)?;
        let mut links = Links::new();
        while self.kind() != Kind::CloseParen {
            let argument = self.argument()?;
            links.push(self.tree, argument);
            if !self.accept(Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::CloseParen)?;
        Ok(links.first)
    }

    fn argument(&mut self) -> Parsed {
        let first = self.at;
        if self.kind() == Kind::Name && self.kind_at(first + 1) == Kind::Assign {
            self.at += 2;
            let value = self.pattern_or_test()?;
            return Ok(self.wrap(Shape::Keyword, first, value));
        }
        let value = if matches!(self.kind(), Kind::Star | Kind::DoubleStar) {
            self.at += 1;
            let child = self.test()?;
            let shape = if self.tokens[first].kind == Kind::Star {
                Shape::Star
            } else {
                Shape::DoubleStar
            };
            self.wrap(shape, first, child)
        } else {
            self.named()?
        };
        if matches!(self.kind(), Kind::For | Kind::Async) {
            return self.comprehension(first, value, Kind::End);
        }
        Ok(value)
    }

    fn pattern_or_test(&mut self) -> Parsed {
        if self.in_pattern {
            self.named()
        } else {
            self.test()
        }
    }

    fn index(&mut self) -> Parsed {
        let first = self.slice()?;
        if self.kind() != Kind::Comma {
            return Ok(first);
        }
        let start = self.start(first);
        let mut links = Links::new();
        links.push(self.tree, first);
        while self.accept(Kind::Comma) {
            if self.kind() == Kind::CloseBracket {
                break;
            }
            let next = self.slice()?;
            links.push(self.tree, next);
        }
        Ok(self.wrap(Shape::Bare, start, links.first))
    }

    fn slice(&mut self) -> Parsed {
        let first = self.at;
        let mut links = Links::new();
        let mut colons = 0;
        loop {
            match self.kind() {
                Kind::Colon => {
                    self.at += 1;
                    colons += 1;
                }
                Kind::Comma | Kind::CloseBracket if colons > 0 => break,
                _ if links.first != NONE && self.kind_at(self.at - 1) != Kind::Colon => break,
                _ => {
                    let bound = self.element()?;
                    links.push(self.tree, bound);
                }
            }
        }
        if colons == 0 {
            return Ok(links.first);
        }
        Ok(self.wrap(Shape::Slice, first, links.first))
    }

    fn comprehension(&mut self, first: usize, element: u32, bracket: Kind) -> Parsed {
        let mut links = Links::new();
        links.push(self.tree, element);
        loop {
            let start = self.at;
            let clause = match self.kind() {
                Kind::For | Kind::Async => {
                    self.accept(Kind::Async);
                    self.expect(Kind::For)?;
                    let target = self.targets()?;
                    self.expect(Kind::In)?;
                    let iterable = self.binary(Precedence::Or)?;
                    self.tree.node(target).next = iterable;
                    let clause = self.wrap(Shape::Clause, start, target);
                    self.tree.node(clause).detail = Kind::For;
                    clause
                }
                Kind::If => {
                    self.at += 1;
                    let condition = self.condition()?;
                    let clause = self.wrap(Shape::Clause, start, condition);
                    self.tree.node(clause).detail = Kind::If;
                    clause
                }
                _ => break,
            };
            links.push(self.tree, clause);
        }
        let id = self.wrap(Shape::Generator, first, links.first);
        self.tree.node(id).detail = bracket;
        Ok(id)
    }

    fn condition(&mut self) -> Parsed {
        let first = self.at;
        let target = self.binary(Precedence::Or)?;
        if !self.accept(Kind::Walrus) {
            return Ok(target);
        }
        let value = self.binary(Precedence::Or)?;
        self.tree.node(target).next = value;
        Ok(self.wrap(Shape::Walrus, first, target))
    }

    /// Parses `for` targets, stopping before `in`.
    pub(crate) fn targets(&mut self) -> Parsed {
        let first = self.target()?;
        if self.kind() != Kind::Comma {
            return Ok(first);
        }
        let start = self.start(first);
        let mut links = Links::new();
        links.push(self.tree, first);
        while self.accept(Kind::Comma) {
            if self.kind() == Kind::In {
                break;
            }
            let next = self.target()?;
            links.push(self.tree, next);
        }
        Ok(self.wrap(Shape::Bare, start, links.first))
    }

    fn target(&mut self) -> Parsed {
        let first = self.at;
        if self.accept(Kind::Star) {
            let child = self.primary()?;
            return Ok(self.wrap(Shape::Star, first, child));
        }
        self.primary()
    }

    fn atom(&mut self) -> Parsed {
        let first = self.at;
        let shape = match self.kind() {
            Kind::Name => Shape::Name,
            Kind::Number => Shape::Number,
            Kind::Ellipsis => Shape::Constant,
            Kind::String => {
                while self.kind_at(self.at + 1) == Kind::String {
                    self.at += 1;
                }
                Shape::String
            }
            Kind::OpenParen => return self.parenthesized(),
            Kind::OpenBracket => return self.collection(Kind::OpenBracket, Kind::CloseBracket),
            Kind::OpenBrace => return self.collection(Kind::OpenBrace, Kind::CloseBrace),
            _ => return self.fail("an expression is missing here"),
        };
        self.at += 1;
        Ok(self.tree.add(shape, first, self.at - 1))
    }

    fn parenthesized(&mut self) -> Parsed {
        let first = self.expect(Kind::OpenParen)?;
        if self.accept(Kind::CloseParen) {
            return Ok(self.wrap(Shape::Tuple, first, NONE));
        }
        let inner = if self.kind() == Kind::Yield {
            self.yielded()?
        } else {
            let element = self.element()?;
            match self.kind() {
                Kind::For | Kind::Async => self.comprehension(first, element, Kind::OpenParen)?,
                Kind::Comma => self.bare(element)?,
                _ => element,
            }
        };
        let last = self.expect(Kind::CloseParen)?;
        let node = self.tree.node(inner);
        if node.paren == NONE && node.shape == Shape::Bare {
            node.shape = Shape::Tuple;
            node.first = first as u32;
            node.last = last as u32;
        } else if node.shape == Shape::Generator
            && node.detail == Kind::OpenParen
            && node.first == first as u32
        {
            node.last = last as u32;
        } else {
            node.paren = first as u32;
        }
        Ok(inner)
    }

    fn collection(&mut self, open: Kind, close: Kind) -> Parsed {
        let first = self.expect(open)?;
        let empty = if open == Kind::OpenBrace {
            Shape::Dict
        } else {
            Shape::List
        };
        let mut shape = empty;
        let mut links = Links::new();
        while self.kind() != close {
            let element = self.collection_element(open)?;
            if open == Kind::OpenBrace
                && !matches!(
                    self.tree.get(element).shape,
                    Shape::Item | Shape::DoubleStar
                )
            {
                shape = Shape::Set;
            }
            if links.first == NONE && matches!(self.kind(), Kind::For | Kind::Async) {
                let id = self.comprehension(first, element, open)?;
                let last = self.expect(close)?;
                self.tree.node(id).last = last as u32;
                return Ok(id);
            }
            links.push(self.tree, element);
            if !self.accept(Kind::Comma) {
                break;
            }
        }
        self.expect(close)?;
        Ok(self.wrap(shape, first, links.first))
    }

    fn collection_element(&mut self, open: Kind) -> Parsed {
        let first = self.at;
        let key = self.element()?;
        if open != Kind::OpenBrace || !self.accept(Kind::Colon) {
            return Ok(key);
        }
        let value = self.pattern_or_test()?;
        self.tree.node(key).next = value;
        Ok(self.wrap(Shape::Item, first, key))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Precedence {
    Or,
    And,
    Compare,
    BitwiseOr,
    BitwiseXor,
    BitwiseAnd,
    Shift,
    Additive,
    Multiplicative,
    Power,
}

impl Precedence {
    /// Ranks `and` with `or`, which break together.
    pub(crate) fn for_breaks(kind: Kind) -> Option<Self> {
        Self::of(kind).map(|precedence| precedence.max(Self::And))
    }

    pub(crate) fn of(kind: Kind) -> Option<Self> {
        Some(match kind {
            Kind::Or => Self::Or,
            Kind::And => Self::And,
            Kind::Compare | Kind::In | Kind::Is | Kind::Not => Self::Compare,
            Kind::Pipe => Self::BitwiseOr,
            Kind::Caret => Self::BitwiseXor,
            Kind::Ampersand => Self::BitwiseAnd,
            Kind::Shift => Self::Shift,
            Kind::Plus | Kind::Minus => Self::Additive,
            Kind::Star | Kind::Slash | Kind::DoubleSlash | Kind::Percent | Kind::At => {
                Self::Multiplicative
            }
            Kind::DoubleStar => Self::Power,
            _ => return None,
        })
    }
}
