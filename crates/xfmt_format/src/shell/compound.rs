use super::{
    parse::Parser,
    token::{Kind, Token},
};
use crate::Unformattable;

/// The line breaks up to a place, to tell whether a command that starts there takes several lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Extent {
    line_breaks: usize,
    broken: usize,
}

impl Parser<'_> {
    pub(super) fn command(&mut self) -> Result<(), Unformattable> {
        if self.compound(false)? {
            return self.redirects();
        }
        self.simple_command()
    }

    fn redirects(&mut self) -> Result<(), Unformattable> {
        self.gap();
        while self.at_redirect() {
            self.redirect()?;
            self.gap();
        }
        Ok(())
    }

    /// Reads a compound command, or returns `false` if none starts here.
    fn compound(&mut self, in_function: bool) -> Result<bool, Unformattable> {
        self.enter()?;
        let keeps_groups = self.keeps_groups && !in_function;
        if self.peek() == Some(b'(') {
            if self.peek_at(1) == Some(b'(') && self.is_arithmetic(self.at) {
                let start = self.at;
                self.brackets(b'(', b')')?;
                let kind = if self.is_posix {
                    Kind::Word
                } else {
                    Kind::Arithmetic
                };
                self.push_from(kind, start);
            } else {
                let open = self.push(Kind::SubshellOpen, 1);
                let block = self.commands()?;
                self.expect(b")", "a `(` is never closed")?;
                self.lay_out(open, &block, keeps_groups);
                self.push(Kind::SubshellClose, 1);
            }
            self.leave();
            return Ok(true);
        }
        match self.reserved() {
            b"{" => {
                let open = self.push(Kind::BraceOpen, 1);
                let start = self.extent();
                let block = self.commands()?;
                self.expect(b"}", "a `{` is never closed")?;
                self.lay_out(open, &block, keeps_groups);
                self.open_if_split(&[open], start);
                self.push(Kind::BraceClose, 1);
            }
            b"[[" => self.test()?,
            b"if" => self.if_command()?,
            b"while" => self.while_command(Kind::While)?,
            b"until" => self.while_command(Kind::Until)?,
            b"for" => self.for_command(Kind::For, 3)?,
            b"select" => self.for_command(Kind::Select, 6)?,
            b"case" => self.case()?,
            b"function" => self.function()?,
            b"coproc" => self.coprocess()?,
            _ => {
                self.leave();
                return Ok(false);
            }
        }
        self.leave();
        Ok(true)
    }

    fn expect(&self, word: &[u8], reason: &'static str) -> Result<(), Unformattable> {
        let is_here = match word {
            [_] => self.starts_with(word),
            _ => self.reserved() == word,
        };
        if is_here { Ok(()) } else { self.fail(reason) }
    }

    fn extent(&self) -> Extent {
        Extent {
            line_breaks: self.line_breaks,
            broken: self.broken,
        }
    }

    /// Opens every body of a command that takes several lines.
    fn open_if_split(&mut self, bodies: &[usize], start: Extent) {
        if self.keeps_groups && self.extent() != start {
            for &body in bodies {
                self.mark(body, Token::BROKEN);
            }
        }
    }

    fn if_command(&mut self) -> Result<(), Unformattable> {
        let start = self.extent();
        let mut bodies = Vec::new();
        let mut open = self.push(Kind::If, 2);
        loop {
            let condition = self.commands()?;
            self.lay_out_condition(open, &condition);
            self.expect(b"then", "an `if` has no `then`")?;
            open = self.push(Kind::Then, 4);
            let body = self.commands()?;
            self.lay_out(open, &body, false);
            self.dedent_comments();
            bodies.push(open);
            if self.reserved() != b"elif" {
                break;
            }
            open = self.push(Kind::Elif, 4);
        }
        if self.reserved() == b"else" {
            open = self.push(Kind::Else, 4);
            let body = self.commands()?;
            self.lay_out(open, &body, false);
            self.dedent_comments();
            bodies.push(open);
        }
        self.expect(b"fi", "an `if` has no `fi`")?;
        self.open_if_split(&bodies, start);
        self.push(Kind::Fi, 2);
        Ok(())
    }

    fn while_command(&mut self, kind: Kind) -> Result<(), Unformattable> {
        let start = self.extent();
        let open = self.push(kind, 5);
        let condition = self.commands()?;
        self.lay_out_condition(open, &condition);
        self.loop_body(start)
    }

    fn for_command(&mut self, kind: Kind, length: usize) -> Result<(), Unformattable> {
        let start = self.extent();
        self.push(kind, length);
        self.gap();
        if self.starts_with(b"((") {
            let start = self.at;
            self.brackets(b'(', b')')?;
            self.push_from(Kind::Arithmetic, start);
        } else {
            self.word()?;
            self.lines()?;
            if self.reserved() == b"in" {
                self.push(Kind::In, 2);
                self.gap();
                while !self.at_end_of_word() {
                    self.word()?;
                    self.gap();
                }
            }
        }
        self.gap();
        if self.peek() == Some(b';') {
            self.at += 1;
        }
        self.lines()?;
        self.loop_body(start)
    }

    fn loop_body(&mut self, start: Extent) -> Result<(), Unformattable> {
        self.expect(b"do", "a loop has no `do`")?;
        let open = self.push(Kind::Do, 2);
        let body = self.commands()?;
        self.lay_out(open, &body, false);
        self.expect(b"done", "a loop has no `done`")?;
        self.open_if_split(&[open], start);
        self.push(Kind::Done, 4);
        Ok(())
    }

    fn case(&mut self) -> Result<(), Unformattable> {
        let start = self.extent();
        let case = self.push(Kind::Case, 4);
        self.gap();
        self.word()?;
        self.lines()?;
        self.expect(b"in", "a `case` has no `in`")?;
        self.push(Kind::In, 2);
        let mut parentheses = Vec::new();
        let mut branches = 0;
        loop {
            self.lines()?;
            if self.reserved() == b"esac" {
                break;
            }
            branches += 1;
            if let Some(open) = self.branch()? {
                parentheses.push(open);
            }
        }
        if parentheses.len() < branches {
            self.drop_tokens(&parentheses);
        }
        if self.keeps_groups && self.extent() != start {
            self.mark(case, Token::BROKEN);
        }
        self.push(Kind::Esac, 4);
        Ok(())
    }

    /// Reads a branch and returns the index of the bracket before its pattern.
    fn branch(&mut self) -> Result<Option<usize>, Unformattable> {
        self.start_command();
        let mut parenthesis = None;
        if self.peek() == Some(b'(') {
            let open = self.push(Kind::PatternOpen, 1);
            self.gap();
            if self.reserved() != b"esac" {
                parenthesis = Some(open);
            }
        }
        loop {
            self.word()?;
            self.gap();
            if self.peek() != Some(b'|') {
                break;
            }
            self.push(Kind::PatternOr, 1);
            self.gap();
        }
        self.expect(b")", "a pattern of a `case` has no `)`")?;
        let open = self.push(Kind::PatternClose, 1);
        let mut block = self.commands()?;
        if self.reserved() == b"esac" {
            block = Self::close_up(&block);
        }
        self.lay_out(open, &block, self.keeps_groups);
        let length = if self.starts_with(b";;&") {
            3
        } else if self.starts_with(b";;") || self.starts_with(b";&") {
            2
        } else {
            self.expect(b"esac", "a branch of a `case` has no `;;`")?;
            0
        };
        if length == 0 {
            self.push_hidden(Kind::BranchEnd);
        } else {
            self.push(Kind::BranchEnd, length);
        }
        Ok(parenthesis)
    }

    fn function(&mut self) -> Result<(), Unformattable> {
        self.push(Kind::Function, 8);
        self.gap();
        self.word()?;
        self.gap();
        if self.peek() == Some(b'(') && self.is_empty_pair() {
            return self.function_body();
        }
        if self.is_posix && self.peek() == Some(b'\n') {
            return self.fail("`function` is only a keyword in Bash. Write `name() {` instead");
        }
        self.body()
    }

    fn is_empty_pair(&self) -> bool {
        let rest = &self.source[self.at + 1..];
        rest.trim_ascii_start().starts_with(b")")
    }

    /// Reads the `()` after the name of a function, and its body.
    pub(super) fn function_body(&mut self) -> Result<(), Unformattable> {
        let start = self.at;
        self.at += 1;
        self.gap();
        if self.peek() != Some(b')') {
            self.at = start;
            return self.fail("a bracket stands where a command cannot have one");
        }
        self.at += 1;
        self.glue();
        self.push_from(Kind::Parentheses, start);
        self.body()
    }

    fn body(&mut self) -> Result<(), Unformattable> {
        self.lines()?;
        if !self.compound(true)? {
            return self.fail("a function has no body");
        }
        self.redirects()
    }

    fn coprocess(&mut self) -> Result<(), Unformattable> {
        self.push(Kind::Word, 6);
        self.gap();
        let rest = &self.source[self.at..];
        let is_name = |byte: &&u8| byte.is_ascii_alphanumeric() || **byte == b'_';
        let length = rest.iter().take_while(is_name).count();
        let after = &rest[length..];
        let has_name = after.starts_with(b" ")
            && matches!(
                after.trim_ascii_start(),
                [b'(', ..] | [b'{', b' ' | b'\n', ..]
            );
        if has_name {
            self.word()?;
            self.gap();
        }
        self.command()
    }

    fn test(&mut self) -> Result<(), Unformattable> {
        self.push(Kind::TestOpen, 2);
        loop {
            self.lines()?;
            if self.reserved() == b"]]" {
                self.push(Kind::TestClose, 2);
                return Ok(());
            }
            let start = self.at;
            match (self.peek(), self.peek_at(1)) {
                (Some(b'&'), Some(b'&')) => {
                    self.push(Kind::And, 2);
                }
                (Some(b'|'), Some(b'|')) => {
                    self.push(Kind::Or, 2);
                }
                (Some(b'('), _) => {
                    self.push(Kind::TestParenthesisOpen, 1);
                }
                (Some(b')'), _) => {
                    self.push(Kind::TestParenthesisClose, 1);
                }
                (Some(b'<' | b'>'), next) if next != Some(b'(') => {
                    self.push(Kind::Word, 1);
                }
                _ => {
                    self.word()?;
                    if &self.source[start..self.at] == b"=~" {
                        self.gap();
                        self.pattern()?;
                    }
                }
            }
        }
    }

    /// Reads the regular expression after `=~`.
    fn pattern(&mut self) -> Result<(), Unformattable> {
        let start = self.at;
        loop {
            match self.peek() {
                None | Some(b' ' | b'\t' | b'\n') => break,
                Some(b'\\') => self.at += 2,
                Some(b'\'') => self.single_quoted()?,
                Some(b'"') => self.double_quoted()?,
                Some(b'`') => self.backquoted()?,
                Some(b'$') => self.quoted_dollar(false)?,
                Some(b'(') => self.brackets(b'(', b')')?,
                Some(b';' | b'&' | b'<' | b'>' | b')') => {
                    return self.fail("this character needs a backslash in a pattern");
                }
                Some(_) => self.at += 1,
            }
        }
        if self.at == start {
            return self.fail("a pattern is missing after `=~`");
        }
        let pattern = self.push_from(Kind::Word, start);
        if self.source[start..self.at].contains(&b'\n') {
            self.mark(pattern, Token::MULTILINE);
        }
        Ok(())
    }
}
