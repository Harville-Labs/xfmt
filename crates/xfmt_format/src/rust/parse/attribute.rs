use super::{
    super::{
        token::Kind,
        tree::{NONE, Shape},
    },
    Parsed, Parser,
};

impl Parser<'_> {
    pub(super) fn outer_attributes(&mut self) -> Parsed<()> {
        loop {
            match self.kind() {
                Kind::OuterDoc => self.bump_raw(),
                Kind::Pound if self.peek(1) == Kind::OpenBracket => {
                    self.bump_raw();
                    self.skip_group()?;
                }
                _ => return Ok(()),
            }
        }
    }

    /// Reads the attributes at the start of a file or block, and leaves a node for them if
    /// there are any.
    pub(super) fn inner_attributes(&mut self) -> Parsed<bool> {
        let mark = self.mark();
        loop {
            match self.kind() {
                Kind::InnerDoc => self.bump_raw(),
                Kind::Pound if self.peek(1) == Kind::Not && self.peek(2) == Kind::OpenBracket => {
                    self.bump_raw();
                    self.bump_raw();
                    self.skip_group()?;
                }
                _ => break,
            }
        }
        if self.at as u32 == mark.first {
            return Ok(false);
        }
        let node = self.close(mark, Shape::InnerAttributes, 0, NONE);
        self.waiting.push(node);
        Ok(true)
    }

    /// Reads a bracket and everything up to the one that closes it, without understanding it.
    /// Returns whether it is on one line.
    pub(super) fn skip_group(&mut self) -> Parsed<bool> {
        let start = self.at;
        let mut open = Vec::new();
        loop {
            let kind = self.kind();
            match kind {
                Kind::OpenParen => open.push(Kind::CloseParen),
                Kind::OpenBracket => open.push(Kind::CloseBracket),
                Kind::OpenBrace => open.push(Kind::CloseBrace),
                Kind::End => return self.problem("this bracket never closes"),
                _ if kind.is_close() && open.pop() != Some(kind) => {
                    return self.problem("this bracket closes a different kind of bracket");
                }
                _ => {}
            }
            self.bump_raw();
            if open.is_empty() {
                break;
            }
        }
        let is_flat = |at: usize| {
            let token = self.tokens[at];
            (at == start || token.lines == 0) && !token.has(super::super::token::MULTILINE)
        };
        Ok((start..self.at).all(is_flat))
    }
}
