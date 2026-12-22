use super::{
    super::{
        token::Kind,
        tree::{EXTRA, FLAT, Id, NONE, PARSED, SPLIT, Shape, TRAILING},
    },
    Mark, Parsed, Parser, flat_if,
};

impl Parser<'_> {
    /// Reads the rest of a macro call after its path.
    pub(super) fn macro_call(&mut self, path: Id) -> Parsed {
        let first = self.tree.node(path).first;
        let mark = Mark {
            first,
            head: first,
            waiting: self.waiting.len(),
        };
        self.bump();
        let op = self.at as u32;
        let close = match self.kind() {
            Kind::OpenBrace => {
                self.gap();
                self.bump_open()?;
                let is_flat = self.is(Kind::CloseBrace);
                self.finish_group(op)?;
                return Ok(self.close(mark, Shape::Macro, flat_if(is_flat), op));
            }
            Kind::OpenParen => Kind::CloseParen,
            Kind::OpenBracket => Kind::CloseBracket,
            _ => return self.unexpected(),
        };
        let is_vec = op - first == 2 && self.tokens[first as usize].text(self.source) == b"vec";
        let start = self.checkpoint();
        if self.retries > 0 {
            let enters = u8::from(!is_vec || self.macro_depth > 0);
            self.macro_depth += usize::from(enters);
            let outer = std::mem::replace(&mut self.allows_struct, true);
            let parsed = self.macro_arguments(close, is_vec);
            self.allows_struct = outer;
            self.macro_depth -= usize::from(enters);
            if let Ok(Some(flags)) = parsed {
                let is_renamed = is_vec && close == Kind::CloseParen;
                let flags = if is_renamed { flags & !FLAT } else { flags };
                return Ok(self.close(mark, Shape::Macro, flags | PARSED, op));
            }
        }
        self.restore(start);
        if self.retries > 0 && self.holds_items() {
            self.macro_depth += 1;
            let parsed = self.macro_items(close);
            self.macro_depth -= 1;
            if parsed.is_ok() {
                return Ok(self.close(mark, Shape::Macro, PARSED | EXTRA, op));
            }
            self.restore(start);
        }
        let is_flat = self.skip_group()?;
        Ok(self.close(mark, Shape::Macro, flat_if(is_flat), op))
    }

    /// Whether what follows the bracket looks like an item.
    fn holds_items(&self) -> bool {
        let kind = self.peek(1);
        matches!(kind, Kind::Pound | Kind::OuterDoc) || self.starts_item_at(1)
    }

    /// Reads items that no comma separates.
    fn macro_items(&mut self, close: Kind) -> Parsed<()> {
        self.bump();
        while !self.is(close) {
            self.space = false;
            let mut mark = self.mark();
            self.outer_attributes()?;
            self.space = false;
            mark.head = self.at as u32;
            if !self.starts_item() {
                return self.unexpected();
            }
            let item = self.item_after(mark)?;
            self.waiting.push(item);
        }
        self.bump();
        Ok(())
    }

    fn bump_open(&mut self) -> Parsed<()> {
        self.bump();
        Ok(())
    }

    /// Reads up to the bracket that closes the one at `open`.
    fn finish_group(&mut self, open: u32) -> Parsed<()> {
        let mut depth = 1;
        while depth > 0 {
            if self.kind().is_open() {
                self.skip_group()?;
                continue;
            }
            if self.kind().is_close() {
                if !self.is(Kind::CloseBrace) {
                    return self.problem("this bracket closes a different kind of bracket");
                }
                depth -= 1;
            }
            if self.is(Kind::End) {
                self.at = open as usize;
                return self.problem("this bracket never closes");
            }
            self.bump_raw();
        }
        Ok(())
    }

    /// Reads the arguments as code. Returns `None` when they are not a list of expressions,
    /// types and patterns.
    fn macro_arguments(&mut self, close: Kind, is_vec: bool) -> Parsed<Option<u8>> {
        let open = self.at as u32;
        let waiting = self.waiting.len();
        self.bump();
        if self.eat(close) {
            return Ok(Some(FLAT));
        }
        let mut flags = 0;
        loop {
            let Some(argument) = self.macro_argument(close)? else {
                return Ok(None);
            };
            self.waiting.push(argument);
            if self.is(close) {
                break;
            }
            if self.is(Kind::Semi) && is_vec && self.waiting.len() - waiting == 1 {
                self.bump();
                self.gap();
                let Some(count) = self.macro_argument(close)? else {
                    return Ok(None);
                };
                self.waiting.push(count);
                if !self.eat(close) {
                    return Ok(None);
                }
                return Ok(Some(FLAT | SPLIT));
            }
            if !self.is(Kind::Comma) {
                return Ok(None);
            }
            if self.peek(1) == close {
                flags = TRAILING;
                if is_vec && self.macro_depth == 0 {
                    self.bump_dropped();
                } else {
                    self.bump();
                }
                break;
            }
            self.bump();
            self.gap();
        }
        let width = self.width(open + 1, self.at as u32);
        let fits = self.fits_in_row(waiting, width);
        self.bump();
        Ok(Some(flags | flat_if(fits)))
    }

    fn macro_argument(&mut self, close: Kind) -> Parsed<Option<Id>> {
        let next = self.peek(1);
        if self.kind().is_keyword() && (next == Kind::Comma || next == close) {
            let mark = self.mark();
            self.bump();
            return Ok(Some(self.close(mark, Shape::Leaf, FLAT, NONE)));
        }
        if self.is(Kind::Lifetime) && next != Kind::Colon {
            return Ok(None);
        }
        let start = self.checkpoint();
        let attempts: [fn(&mut Self) -> Parsed; 3] = [
            Self::expression,
            Self::type_,
            Self::pattern_without_alternatives,
        ];
        for attempt in attempts {
            if self.retries == 0 {
                break;
            }
            if let Ok(node) = attempt(self) {
                return Ok(Some(node));
            }
            self.restore(start);
        }
        Ok(None)
    }
}
