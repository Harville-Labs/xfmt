use super::{
    super::{token::Kind, tree::Node},
    Mark, Parsed, Parser,
};

impl Parser<'_> {
    /// Reads a type, or a list of types where one can stand.
    pub(super) fn type_(&mut self) -> Parsed {
        self.nested(|p| {
            let mark = p.mark();
            let mut operator = p.peek();
            let is_led = matches!(operator, Kind::Pipe | Kind::Ampersand);
            if is_led {
                p.advance();
            }
            p.optional_type()?;
            if !is_led {
                operator = p.peek();
            }
            let kind = match operator {
                Kind::Pipe => Node::Union,
                Kind::Ampersand => Node::Intersection,
                _ => return Ok(()),
            };
            while p.take(operator) {
                p.optional_type()?;
            }
            if matches!(p.peek(), Kind::Pipe | Kind::Ampersand) {
                return p.error("`|` and `&` need parentheses between them");
            }
            p.finish(mark, kind);
            Ok(())
        })
    }

    fn optional_type(&mut self) -> Parsed {
        let mark = self.mark();
        self.simple_type()?;
        while self.take(Kind::Question) {
            self.finish(mark, Node::Optional);
        }
        Ok(())
    }

    fn simple_type(&mut self) -> Parsed {
        let mark = self.mark();
        let kind = match self.peek() {
            Kind::Nil | Kind::True | Kind::False | Kind::String | Kind::LongString => {
                self.advance();
                Node::TypeLiteral
            }
            Kind::Name if self.word_at(0) == b"typeof" && self.peek_at(1) == Kind::LeftParen => {
                self.at += 2;
                self.expression()?;
                self.expect(Kind::RightParen, "`)` should end this `typeof`")?;
                Node::Typeof
            }
            Kind::Name => self.type_name()?,
            Kind::Dots => {
                self.advance();
                self.type_()?;
                Node::Variadic
            }
            Kind::LeftBrace => {
                self.type_table()?;
                Node::TypeTable
            }
            Kind::LeftParen | Kind::Less => self.function_type_or_pack(mark)?,
            _ => return self.error("a type should stand here"),
        };
        self.finish(mark, kind);
        Ok(())
    }

    fn type_name(&mut self) -> Parsed<Node> {
        self.advance();
        if self.take(Kind::Dots) {
            return Ok(Node::Variadic);
        }
        while self.take(Kind::Period) {
            self.name()?;
        }
        if self.peek() == Kind::Less {
            self.type_arguments()?;
        }
        Ok(Node::TypeName)
    }

    pub(super) fn type_arguments(&mut self) -> Parsed {
        let mark = self.mark();
        self.advance();
        if self.peek() != Kind::Greater {
            self.type_()?;
            while self.take(Kind::Comma) {
                self.type_()?;
            }
        }
        self.expect(Kind::Greater, "`>` should end these types")?;
        self.finish(mark, Node::TypeArguments);
        Ok(())
    }

    fn type_table(&mut self) -> Parsed {
        self.advance();
        while self.peek() != Kind::RightBrace {
            let mark = self.mark();
            let has_access = matches!(self.word_at(0), b"read" | b"write")
                && matches!(
                    self.peek_at(1),
                    Kind::Name | Kind::LeftSquare | Kind::LeftBrace | Kind::LeftParen
                );
            self.at += u32::from(has_access);
            if self.take(Kind::LeftSquare) {
                self.type_()?;
                self.expect(Kind::RightSquare, "`]` should end this key")?;
                self.expect(Kind::Colon, "`:` should follow this key")?;
                self.type_()?;
                self.finish(mark, Node::TypeIndexer);
            } else if self.peek() == Kind::Name && self.peek_at(1) == Kind::Colon {
                self.at += 2;
                self.type_()?;
                self.finish(mark, Node::TypeProperty);
            } else {
                self.type_()?;
                if has_access {
                    self.finish(mark, Node::TypeItem);
                }
                break;
            }
            if !self.peek().is_separator() {
                break;
            }
            self.advance();
        }
        self.expect(Kind::RightBrace, "`}` should end this type")
    }

    fn function_type_or_pack(&mut self, mark: Mark) -> Parsed<Node> {
        let has_generics = self.peek() == Kind::Less;
        if has_generics {
            self.generics()?;
        }
        let list = self.mark();
        self.expect(Kind::LeftParen, "`(` should stand here")?;
        let mut has_names = false;
        while self.peek() != Kind::RightParen {
            let item = self.mark();
            if self.peek() == Kind::Name && self.peek_at(1) == Kind::Colon {
                self.at += 2;
                self.type_()?;
                self.finish(item, Node::NamedType);
                has_names = true;
            } else {
                self.type_()?;
            }
            if !self.take(Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::RightParen, "`)` should stand here")?;
        if self.peek() == Kind::Arrow {
            self.finish(list, Node::TypeParameters);
            self.advance();
            self.type_()?;
            return Ok(Node::FunctionType);
        }
        if has_generics || has_names {
            return self.error("`->` should follow these parameters");
        }
        let count = self.waiting.len() - mark.waiting;
        let is_pack = count != 1 || self.last_kind() == Some(Node::Variadic);
        Ok(if is_pack {
            Node::TypePack
        } else {
            Node::TypeParenthesized
        })
    }

    pub(super) fn generics(&mut self) -> Parsed {
        let mark = self.mark();
        self.advance();
        while self.peek() != Kind::Greater {
            let generic = self.mark();
            self.name()?;
            self.take(Kind::Dots);
            if self.take(Kind::Assign) {
                self.type_()?;
            }
            self.finish(generic, Node::Generic);
            if !self.take(Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::Greater, "`>` should end these type parameters")?;
        self.finish(mark, Node::Generics);
        Ok(())
    }
}
