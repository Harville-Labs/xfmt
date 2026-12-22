use super::{
    node::{Links, NONE, Shape},
    parse::{Parsed, Parser},
    precedence::Precedence,
    token::Kind,
};

impl Parser<'_> {
    pub(super) fn primary(&mut self) -> Parsed {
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
