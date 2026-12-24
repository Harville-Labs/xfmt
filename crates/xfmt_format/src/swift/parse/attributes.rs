use super::{Flavor, Node, Parsed, Parser, statements::Content};
use crate::swift::token::Kind;

impl Parser<'_> {
    /// Reads the attributes before a declaration, which may be none.
    pub(super) fn attributes(&mut self) -> Parsed {
        let mark = self.mark();
        while self.starts_attribute() {
            if self.is(Kind::PoundIf) {
                self.conditional(Content::Attributes)?;
            } else {
                self.attribute()?;
            }
        }
        self.finish(Node::AttributeList, mark);
        Ok(())
    }

    pub(super) fn type_attribute(&mut self) -> Parsed {
        let name = self.after();
        let takes_no_arguments = !name.is_module_selector()
            && matches!(
                name.word(),
                "_local"
                    | "_noMetadata"
                    | "async"
                    | "escaping"
                    | "noDerivative"
                    | "noescape"
                    | "preconcurrency"
                    | "retroactive"
                    | "Sendable"
                    | "unchecked"
                    | "autoclosure"
            );
        if takes_no_arguments {
            return self.plain_attribute();
        }
        self.attribute()
    }

    fn plain_attribute(&mut self) -> Parsed {
        let mark = self.mark();
        self.eat();
        let name = self.mark();
        self.eat();
        self.finish(Node::IdentifierType, name);
        self.finish(Node::Attribute, mark);
        Ok(())
    }

    fn attribute(&mut self) -> Parsed {
        let mark = self.mark();
        let name = if self.after().is_module_selector() {
            ""
        } else {
            self.after().word()
        };
        if matches!(name, "rethrows" | "Sendable") {
            return self.plain_attribute();
        }
        self.expect(Kind::At)?;
        self.attribute_name()?;
        if self.takes_attribute_arguments() {
            self.eat();
            self.attribute_arguments(name)?;
            self.expect(Kind::RightParen)?;
        }
        self.finish(Node::Attribute, mark);
        Ok(())
    }

    fn attribute_arguments(&mut self, name: &str) -> Parsed {
        match name {
            "available" | "_spi_available" => self.availability(),
            "backDeployed" | "_backDeploy" => {
                let mark = self.mark();
                self.expect_word("before")?;
                self.expect(Kind::Colon)?;
                self.platform_versions()?;
                self.finish(Node::BackDeployed, mark);
                Ok(())
            }
            "_originallyDefinedIn" => {
                let mark = self.mark();
                self.expect_word("module")?;
                self.expect(Kind::Colon)?;
                self.string()?;
                self.expect(Kind::Comma)?;
                self.platform_versions()?;
                self.finish(Node::OriginallyDefinedIn, mark);
                Ok(())
            }
            "objc" => self.selector(),
            "abi"
            | "differentiable"
            | "derivative"
            | "transpose"
            | "specialized"
            | "_specialize"
            | "_dynamicReplacement"
            | "_documentation"
            | "_effects"
            | "_implements" => self.other_arguments(),
            "attached" | "freestanding" => self.arguments(Flavor::Attribute),
            _ => self.arguments(Flavor::Basic),
        }
    }

    fn other_arguments(&mut self) -> Parsed {
        let mark = self.mark();
        let mut depth = 0_usize;
        loop {
            match self.current.kind {
                Kind::Eof => return self.unexpected(),
                Kind::LeftParen | Kind::LeftSquare | Kind::LeftBrace => depth += 1,
                Kind::RightParen | Kind::RightSquare | Kind::RightBrace => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                _ => {}
            }
            self.eat();
        }
        self.finish(Node::OtherArguments, mark);
        Ok(())
    }

    fn selector(&mut self) -> Parsed {
        let mark = self.mark();
        loop {
            let piece = self.mark();
            match self.current.kind {
                Kind::Colon => self.eat(),
                Kind::ColonColon => {
                    self.eat_prefix(1, Kind::Colon);
                    self.finish(Node::SelectorPiece, piece);
                    let next = self.mark();
                    self.eat_as(Kind::Colon);
                    self.finish(Node::SelectorPiece, next);
                    continue;
                }
                Kind::Identifier | Kind::Wildcard | Kind::Keyword => {
                    self.eat_as(Kind::Identifier);
                    if self.is(Kind::Colon) {
                        self.eat();
                    } else if self.is(Kind::ColonColon) {
                        self.eat_prefix(1, Kind::Colon);
                    }
                }
                _ => break,
            }
            self.finish(Node::SelectorPiece, piece);
        }
        self.finish(Node::SelectorPieceList, mark);
        Ok(())
    }

    /// Reads what `@available` and `#available` list.
    pub(super) fn availability(&mut self) -> Parsed {
        let mark = self.mark();
        while !self.is(Kind::RightParen) {
            let argument = self.mark();
            let next = self.peek();
            if self.is(Kind::Identifier) && next.kind == Kind::Colon {
                self.eat();
                self.eat();
                if self.is(Kind::String) || self.is(Kind::MultilineString) {
                    self.string()?;
                } else {
                    self.version()?;
                }
                self.finish(Node::AvailabilityLabeled, argument);
            } else if self.is(Kind::Identifier) && matches!(next.kind, Kind::Integer | Kind::Float)
            {
                self.platform_version()?;
            } else if self.current.kind.is_operator() || self.is(Kind::Identifier) {
                self.eat();
            } else {
                return self.unexpected();
            }
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::AvailabilityArgument, argument);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::AvailabilityList, mark);
        Ok(())
    }

    fn platform_versions(&mut self) -> Parsed {
        let mark = self.mark();
        loop {
            let item = self.mark();
            self.platform_version()?;
            let goes_on = self.take(Kind::Comma);
            self.finish(Node::PlatformVersionItem, item);
            if !goes_on {
                break;
            }
        }
        self.finish(Node::PlatformVersionList, mark);
        Ok(())
    }

    fn platform_version(&mut self) -> Parsed {
        let mark = self.mark();
        self.expect(Kind::Identifier)?;
        if matches!(self.current.kind, Kind::Integer | Kind::Float) {
            self.version()?;
        } else if self.is_operator("*") {
            self.eat();
        }
        self.finish(Node::PlatformVersion, mark);
        Ok(())
    }

    fn version(&mut self) -> Parsed {
        if !matches!(self.current.kind, Kind::Integer | Kind::Float) {
            return self.unexpected();
        }
        self.eat();
        while self.is(Kind::Period) && self.peek_is(Kind::Integer) {
            self.eat();
            self.eat();
        }
        Ok(())
    }
}
