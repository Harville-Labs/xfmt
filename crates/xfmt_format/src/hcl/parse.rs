use super::token::{Kind, Token};
use crate::Unformattable;

const MAX_DEPTH: usize = 128;
const DEEP: &str = "it is nested too deeply";
const NO_VALUE: &str = "a value is missing or is not valid HCL";
const NO_ITEM: &str = "a name followed by `=` or a block has to start here";
const NOT_ENDED: &str = "something follows a finished line";
const NOT_CLOSED: &str = "a bracket is not closed, or something in it is not valid HCL";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// `name = value`. The value reaches from `open` up to `end`.
    Attribute,
    /// `name "label" { ... }`. The braces are at `open` and `end`.
    Block,
}

/// A line or a block of a file, by the indexes of its tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub kind: ItemKind,
    /// The index of the block around it.
    pub parent: Option<usize>,
    pub name: usize,
    pub open: usize,
    pub end: usize,
}

pub(super) struct Parser<'a> {
    source: &'a [u8],
    tokens: &'a [Token],
    items: &'a mut Vec<Item>,
    at: usize,
    depth: usize,
    /// Whether line breaks mean nothing, as between parentheses.
    skips_lines: bool,
}

/// Reads the items of a file, in the order in which they start.
pub(super) fn read(
    source: &[u8],
    tokens: &[Token],
    items: &mut Vec<Item>,
) -> Result<(), Unformattable> {
    items.clear();
    let mut parser = Parser {
        source,
        tokens,
        items,
        at: 0,
        depth: 0,
        skips_lines: false,
    };
    parser.body(None)?;
    if parser.peek().is_some() {
        return parser.fail(NO_ITEM);
    }
    Ok(())
}

type Parsed = Result<(), Unformattable>;

impl Parser<'_> {
    fn fail<T>(&self, reason: &'static str) -> Result<T, Unformattable> {
        let token = self.tokens.get(self.at).or(self.tokens.last());
        Err(Unformattable {
            offset: token.map_or(0, Token::start),
            reason,
        })
    }

    fn ends_line(&self, token: &Token) -> bool {
        token.kind == Kind::Newline
            || (token.kind == Kind::Comment && !token.text(self.source).starts_with(b"/*"))
    }

    /// Returns the next token that means something, with a line comment as the end of its line.
    fn peek(&mut self) -> Option<Kind> {
        while let Some(token) = self.tokens.get(self.at) {
            let ends_line = self.ends_line(token);
            if ends_line && !self.skips_lines {
                return Some(Kind::Newline);
            }
            if !ends_line && token.kind != Kind::Comment {
                return Some(token.kind);
            }
            self.at += 1;
        }
        None
    }

    fn eat(&mut self, kind: Kind) -> bool {
        let is_next = self.peek() == Some(kind);
        self.at += usize::from(is_next);
        is_next
    }

    fn expect(&mut self, kind: Kind, reason: &'static str) -> Parsed {
        if self.eat(kind) {
            Ok(())
        } else {
            self.fail(reason)
        }
    }

    fn eat_word(&mut self, word: &[u8]) -> bool {
        let is_next = self.peek() == Some(Kind::Name)
            && self
                .tokens
                .get(self.at)
                .is_some_and(|token| token.text(self.source) == word);
        self.at += usize::from(is_next);
        is_next
    }

    fn body(&mut self, parent: Option<usize>) -> Parsed {
        loop {
            while self.eat(Kind::Newline) {}
            if self.peek() != Some(Kind::Name) {
                return Ok(());
            }
            self.item(parent)?;
            if self.peek().is_some() {
                self.expect(Kind::Newline, NOT_ENDED)?;
            }
        }
    }

    fn item(&mut self, parent: Option<usize>) -> Parsed {
        let name = self.at;
        self.at += 1;
        let index = self.items.len();
        let is_attribute = self.eat(Kind::Equal);
        self.items.push(Item {
            kind: if is_attribute {
                ItemKind::Attribute
            } else {
                ItemKind::Block
            },
            parent,
            name,
            open: 0,
            end: 0,
        });
        if is_attribute {
            self.peek();
            self.items[index].open = self.at;
            self.expression()?;
            self.items[index].end = self.at;
            return Ok(());
        }
        loop {
            match self.peek() {
                Some(Kind::Name) => self.at += 1,
                Some(Kind::OpenQuote) => {
                    self.at += 1;
                    self.eat(Kind::Text);
                    self.expect(Kind::CloseQuote, NO_ITEM)?;
                }
                _ => break,
            }
        }
        self.items[index].open = self.at;
        self.expect(Kind::OpenBrace, NO_ITEM)?;
        self.nest(|parser| match parser.peek() {
            Some(Kind::Name) => parser.item(Some(index)),
            _ => parser.body(Some(index)),
        })?;
        self.peek();
        self.items[index].end = self.at;
        self.expect(Kind::CloseBrace, NO_ITEM)
    }

    fn nest(&mut self, read: impl FnOnce(&mut Self) -> Parsed) -> Parsed {
        if self.depth >= MAX_DEPTH {
            return self.fail(DEEP);
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    /// Reads something in which line breaks do or don't matter, up to a closing token.
    fn inside(
        &mut self,
        skips_lines: bool,
        close: Kind,
        read: impl FnOnce(&mut Self) -> Parsed,
    ) -> Parsed {
        let outer = std::mem::replace(&mut self.skips_lines, skips_lines);
        self.nest(read)?;
        self.expect(close, NOT_CLOSED)?;
        self.skips_lines = outer;
        Ok(())
    }

    fn expression(&mut self) -> Parsed {
        self.nest(|parser| {
            parser.operand()?;
            while matches!(
                parser.peek(),
                Some(Kind::Comparison | Kind::Arithmetic | Kind::Minus | Kind::Star)
            ) {
                parser.at += 1;
                parser.operand()?;
            }
            if parser.eat(Kind::Question) {
                parser.expression()?;
                parser.expect(Kind::Colon, NO_VALUE)?;
                parser.expression()?;
            }
            Ok(())
        })
    }

    fn operand(&mut self) -> Parsed {
        while self.eat(Kind::Minus) || self.eat(Kind::Bang) {}
        match self.peek() {
            Some(Kind::Number) => self.at += 1,
            Some(Kind::Name) => {
                self.at += 1;
                let mut is_call = false;
                while self.eat(Kind::Namespace) {
                    self.expect(Kind::Name, NO_VALUE)?;
                    is_call = true;
                }
                if self.eat(Kind::OpenParen) {
                    self.inside(true, Kind::CloseParen, |parser| {
                        parser.list(Kind::CloseParen)
                    })?;
                } else if is_call {
                    return self.fail(NO_VALUE);
                }
            }
            Some(Kind::OpenParen) => {
                self.at += 1;
                self.inside(true, Kind::CloseParen, Self::expression)?;
            }
            Some(Kind::OpenBracket) => {
                self.at += 1;
                self.inside(true, Kind::CloseBracket, |parser| {
                    if parser.eat_word(b"for") {
                        parser.comprehension()
                    } else {
                        parser.list(Kind::CloseBracket)
                    }
                })?;
            }
            Some(Kind::OpenBrace) => {
                self.at += 1;
                self.object()?;
            }
            Some(Kind::OpenQuote) => {
                self.at += 1;
                self.template(Kind::CloseQuote)?;
            }
            Some(Kind::OpenHeredoc) => {
                self.at += 1;
                self.template(Kind::CloseHeredoc)?;
            }
            _ => return self.fail(NO_VALUE),
        }
        self.path()
    }

    /// Reads `.name`, `[index]` and `.*` after a value.
    fn path(&mut self) -> Parsed {
        loop {
            if self.eat(Kind::Dot) {
                if !matches!(
                    self.peek(),
                    Some(Kind::Name | Kind::Number | Kind::Star)
                ) {
                    return self.fail(NO_VALUE);
                }
                self.at += 1;
            } else if self.eat(Kind::OpenBracket) {
                self.inside(true, Kind::CloseBracket, |parser| {
                    if parser.eat(Kind::Star) {
                        Ok(())
                    } else {
                        parser.expression()
                    }
                })?;
            } else {
                return Ok(());
            }
        }
    }

    fn list(&mut self, close: Kind) -> Parsed {
        while self.peek() != Some(close) {
            self.expression()?;
            if self.eat(Kind::Ellipsis) || !self.eat(Kind::Comma) {
                break;
            }
        }
        Ok(())
    }

    fn object(&mut self) -> Parsed {
        let start = self.at;
        let outer = std::mem::replace(&mut self.skips_lines, true);
        let is_comprehension = self.eat_word(b"for") && self.peek() == Some(Kind::Name);
        self.skips_lines = outer;
        if is_comprehension {
            return self.inside(true, Kind::CloseBrace, Self::comprehension);
        }
        self.at = start;
        self.inside(false, Kind::CloseBrace, |parser| {
            loop {
                while parser.eat(Kind::Newline) {}
                if parser.peek() == Some(Kind::CloseBrace) {
                    return Ok(());
                }
                parser.expression()?;
                if !parser.eat(Kind::Equal) {
                    parser.expect(Kind::Colon, NOT_CLOSED)?;
                }
                parser.expression()?;
                if !parser.eat(Kind::Comma) && parser.peek() != Some(Kind::Newline) {
                    return Ok(());
                }
            }
        })
    }

    /// Reads what follows `for`.
    fn comprehension(&mut self) -> Parsed {
        self.names_in()?;
        self.expect(Kind::Colon, NOT_CLOSED)?;
        self.expression()?;
        if self.eat(Kind::Arrow) {
            self.expression()?;
            self.eat(Kind::Ellipsis);
        }
        if self.eat_word(b"if") {
            self.expression()?;
        }
        Ok(())
    }

    fn names_in(&mut self) -> Parsed {
        self.expect(Kind::Name, NOT_CLOSED)?;
        if self.eat(Kind::Comma) {
            self.expect(Kind::Name, NOT_CLOSED)?;
        }
        if !self.eat_word(b"in") {
            return self.fail(NOT_CLOSED);
        }
        self.expression()
    }

    /// Reads the text and the values in it, up to the end of a string or heredoc.
    fn template(&mut self, close: Kind) -> Parsed {
        loop {
            match self.tokens.get(self.at).map(|token| token.kind) {
                Some(Kind::Text) => self.at += 1,
                Some(Kind::OpenTemplate) => {
                    self.at += 1;
                    self.inside(true, Kind::CloseTemplate, Self::expression)?;
                }
                Some(Kind::OpenDirective) => {
                    self.at += 1;
                    self.inside(true, Kind::CloseTemplate, Self::directive)?;
                }
                Some(kind) if kind == close => {
                    self.at += 1;
                    return Ok(());
                }
                _ => return self.fail(NOT_CLOSED),
            }
        }
    }

    fn directive(&mut self) -> Parsed {
        if self.eat_word(b"if") {
            self.expression()
        } else if self.eat_word(b"for") {
            self.names_in()
        } else if [&b"else"[..], b"endif", b"endfor"]
            .iter()
            .any(|word| self.eat_word(word))
        {
            Ok(())
        } else {
            self.fail(NOT_CLOSED)
        }
    }
}
