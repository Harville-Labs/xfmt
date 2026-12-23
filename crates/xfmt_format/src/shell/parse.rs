use memchr::{memchr, memrchr};

use super::{
    MAX_DEPTH,
    dialect::{self, Dialect},
    token::{Kind, Token},
};
use crate::Unformattable;

pub(super) struct Heredoc {
    pub(super) end: Vec<u8>,
    pub(super) strips_tabs: bool,
    pub(super) is_quoted: bool,
}

/// How the author laid out the commands between two keywords or brackets.
#[derive(Default)]
pub(super) struct Block {
    count: usize,
    /// A line break comes before the first command.
    leads: bool,
    /// A line break comes before the first command or after the last one.
    is_open: bool,
    has_line_break: bool,
}

/// What to record about the next token.
#[derive(Default)]
struct Next {
    lines: u8,
    continues: bool,
    is_glued: bool,
    starts: bool,
}

/// Reads a script into tokens and records which blocks need several lines.
pub(super) struct Parser<'a> {
    pub(super) source: &'a [u8],
    pub(super) at: usize,
    pub(super) tokens: &'a mut Vec<Token>,
    /// The commands inside double quotes and expansions, which keep their layout.
    pub(super) quoted: &'a mut Vec<Token>,
    pub(super) quotes: usize,
    pub(super) heredocs: Vec<Heredoc>,
    /// Counts line breaks between tokens, so that a difference shows whether there were any.
    pub(super) line_breaks: usize,
    pub(super) is_posix: bool,
    pub(super) keeps_groups: bool,
    pub(super) unclosed_until: usize,
    /// How many blocks need several lines so far.
    pub(super) broken: usize,
    next: Next,
    depth: usize,
}

impl<'a> Parser<'a> {
    pub(super) fn new(
        source: &'a [u8],
        tokens: &'a mut Vec<Token>,
        quoted: &'a mut Vec<Token>,
        keeps_groups: bool,
    ) -> Self {
        tokens.clear();
        quoted.clear();
        Self {
            source,
            at: 0,
            tokens,
            quoted,
            quotes: 0,
            heredocs: Vec::new(),
            line_breaks: 0,
            is_posix: dialect::of(source) == Some(Dialect::Posix),
            keeps_groups,
            unclosed_until: 0,
            broken: 0,
            next: Next::default(),
            depth: 0,
        }
    }

    pub(super) fn script(&mut self) -> Result<(), Unformattable> {
        self.commands()?;
        if self.at < self.source.len() {
            return self.fail("a keyword or a bracket has nothing to close");
        }
        if !self.heredocs.is_empty() {
            return self.fail("a here-document never ends");
        }
        Ok(())
    }

    pub(super) fn peek(&self) -> Option<u8> {
        self.source.get(self.at).copied()
    }

    pub(super) fn peek_at(&self, distance: usize) -> Option<u8> {
        self.source.get(self.at + distance).copied()
    }

    pub(super) fn starts_with(&self, text: &[u8]) -> bool {
        self.source
            .get(self.at..)
            .is_some_and(|rest| rest.starts_with(text))
    }

    pub(super) fn fail<T>(&self, reason: &'static str) -> Result<T, Unformattable> {
        Err(Unformattable {
            offset: self.at.min(self.source.len()),
            reason,
        })
    }

    pub(super) fn enter(&mut self) -> Result<(), Unformattable> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.fail("it is nested too deeply");
        }
        Ok(())
    }

    pub(super) fn leave(&mut self) {
        self.depth -= 1;
    }

    fn list(&mut self) -> &mut Vec<Token> {
        if self.quotes > 0 {
            self.quoted
        } else {
            self.tokens
        }
    }

    /// Adds the token between an offset and the current position, and returns its index.
    pub(super) fn push_from(&mut self, kind: Kind, start: usize) -> usize {
        let narrow = |offset: usize| u32::try_from(offset).unwrap_or(u32::MAX);
        let flag = |is_set: bool, flag: u8| if is_set { flag } else { 0 };
        let flags = flag(std::mem::take(&mut self.next.starts), Token::STARTS)
            | flag(std::mem::take(&mut self.next.is_glued), Token::GLUED)
            | flag(std::mem::take(&mut self.next.continues), Token::CONTINUES);
        let token = Token {
            start: narrow(start),
            end: narrow(self.at),
            kind,
            lines: std::mem::take(&mut self.next.lines),
            flags,
        };
        let list = self.list();
        list.push(token);
        list.len() - 1
    }

    pub(super) fn push(&mut self, kind: Kind, length: usize) -> usize {
        let start = self.at;
        self.at += length;
        self.push_from(kind, start)
    }

    /// Adds a token that the source leaves out, so that the next one keeps its line break.
    pub(super) fn push_hidden(&mut self, kind: Kind) {
        let next = std::mem::take(&mut self.next);
        self.push(kind, 0);
        self.next = next;
    }

    /// Reads the commands of a substitution in quotes, which the word around it hides.
    pub(super) fn quoted_substitution(&mut self) -> Result<(), Unformattable> {
        let next = std::mem::take(&mut self.next);
        let line_breaks = self.line_breaks;
        self.quotes += 1;
        self.substitution()?;
        self.quotes -= 1;
        self.next = next;
        self.line_breaks = line_breaks;
        Ok(())
    }

    pub(super) fn glue(&mut self) {
        self.next.is_glued = true;
    }

    pub(super) fn unglue(&mut self) {
        self.next.is_glued = false;
    }

    pub(super) fn start_command(&mut self) {
        self.next.starts = true;
    }

    pub(super) fn mark(&mut self, index: usize, flag: u8) {
        self.list()[index].flags |= flag;
        self.broken += usize::from(flag == Token::BROKEN);
    }

    /// Removes tokens, given in order, that each stand before the word that starts a command.
    pub(super) fn drop_tokens(&mut self, indices: &[usize]) {
        let Some(&first) = indices.first() else {
            return;
        };
        let list = self.list();
        let mut dropped = indices.iter().peekable();
        let mut kept = first;
        let mut lines = None;
        for index in first..list.len() {
            let mut token = list[index];
            if dropped.next_if(|&&dropped| dropped == index).is_some() {
                lines = Some(token.lines);
                continue;
            }
            if let Some(lines) = lines.take() {
                token.lines = lines;
                token.flags |= Token::STARTS;
            }
            list[kept] = token;
            kept += 1;
        }
        list.truncate(kept);
    }

    /// Skips spaces and backslashes at the end of a line.
    pub(super) fn gap(&mut self) {
        loop {
            match self.peek() {
                Some(b' ' | b'\t') => self.at += 1,
                Some(b'\\') if self.peek_at(1) == Some(b'\n') => {
                    self.at += 2;
                    self.next.continues = true;
                    self.line_breaks += 1;
                }
                _ => return,
            }
        }
    }

    /// Skips spaces, line breaks and comments, and reads the here-documents that start after them.
    pub(super) fn lines(&mut self) -> Result<(), Unformattable> {
        loop {
            self.gap();
            match self.peek() {
                Some(b'\n') => {
                    self.at += 1;
                    self.line_breaks += 1;
                    self.next.lines = (self.next.lines + 1).min(2);
                    if !self.heredocs.is_empty() {
                        self.heredoc_bodies()?;
                    }
                }
                Some(b'#') => self.comment(),
                _ => return Ok(()),
            }
        }
    }

    pub(super) fn comment(&mut self) {
        let start = self.at;
        let rest = &self.source[start..];
        let end = start + memchr(b'\n', rest).unwrap_or(rest.len());
        self.at = start + self.source[start..end].trim_ascii_end().len();
        let starts = std::mem::take(&mut self.next.starts);
        self.push_from(Kind::Comment, start);
        self.next.starts = starts;
        self.at = end;
    }

    fn heredoc_bodies(&mut self) -> Result<(), Unformattable> {
        for heredoc in std::mem::take(&mut self.heredocs) {
            let start = self.at;
            let mut joins_next = false;
            loop {
                let rest = &self.source[self.at..];
                if rest.is_empty() {
                    self.at = start;
                    return self.fail("a here-document never ends");
                }
                let length = memchr(b'\n', rest).unwrap_or(rest.len());
                let line = &rest[..length];
                let tabs = line.iter().take_while(|&&byte| byte == b'\t').count();
                let kept = if heredoc.strips_tabs { tabs } else { 0 };
                self.at += length;
                if !joins_next && line[kept..] == *heredoc.end {
                    break;
                }
                let slashes = line.iter().rev().take_while(|&&byte| byte == b'\\');
                joins_next = !heredoc.is_quoted && slashes.count() % 2 == 1;
                self.at = (self.at + 1).min(self.source.len());
            }
            let body = self.push_from(Kind::HeredocBody, start);
            self.mark(body, Token::MULTILINE);
            self.next.lines = 0;
            if self.peek() == Some(b'\n') {
                self.at += 1;
                self.next.lines = 1;
            }
        }
        Ok(())
    }

    /// Reads commands until a keyword or a bracket that isn't part of one.
    pub(super) fn commands(&mut self) -> Result<Block, Unformattable> {
        let mut block = Block::default();
        let first_line = self.line_breaks;
        let mut last_line = first_line;
        let mut last_token = 0;
        loop {
            self.lines()?;
            if block.count == 1 && self.only_heredocs_follow(last_token) {
                last_line = self.line_breaks;
            }
            if block.count == 0 {
                block.leads = self.line_breaks != first_line;
                block.is_open = block.leads;
            }
            if self.at_end_of_commands() {
                block.is_open |= self.line_breaks != last_line;
                block.has_line_break = self.line_breaks != first_line;
                return Ok(block);
            }
            self.next.starts = true;
            self.chain()?;
            block.count += 1;
            last_line = self.line_breaks;
            self.gap();
            match self.peek() {
                Some(b'&') => {
                    self.push(Kind::Background, 1);
                }
                Some(b';') if self.peek_at(1) != Some(b';') && self.peek_at(1) != Some(b'&') => {
                    self.at += 1;
                }
                None | Some(b'\n' | b'#' | b')' | b';') => {}
                _ if self.at_end_of_commands() => {}
                _ => return self.fail("a command does not end here"),
            }
            last_token = self.list().len();
        }
    }

    fn only_heredocs_follow(&mut self, index: usize) -> bool {
        let is_on_next_line = self.next.lines == 1;
        let added = &self.list()[index..];
        let are_heredocs = added.iter().all(|token| token.kind == Kind::HeredocBody);
        is_on_next_line && !added.is_empty() && are_heredocs
    }

    fn at_end_of_commands(&self) -> bool {
        match self.peek() {
            None | Some(b')') => true,
            Some(b';') => matches!(self.peek_at(1), Some(b';' | b'&')),
            _ => matches!(
                self.reserved(),
                b"then" | b"elif" | b"else" | b"fi" | b"do" | b"done" | b"esac" | b"}"
            ),
        }
    }

    fn chain(&mut self) -> Result<(), Unformattable> {
        loop {
            self.pipeline()?;
            self.gap();
            let kind = match self.source.get(self.at..self.at + 2) {
                Some(b"&&") => Kind::And,
                Some(b"||") => Kind::Or,
                _ => return Ok(()),
            };
            self.push(kind, 2);
            self.lines()?;
        }
    }

    fn pipeline(&mut self) -> Result<(), Unformattable> {
        while self.reserved() == b"!" {
            self.push(Kind::Not, 1);
            self.gap();
        }
        if self.reserved() == b"time" {
            self.push(Kind::Word, 4);
            self.gap();
            if self.reserved() == b"-p" {
                self.push(Kind::Word, 2);
                self.gap();
            }
            if matches!(self.peek(), None | Some(b'\n' | b';' | b'#' | b')')) {
                return Ok(());
            }
        }
        loop {
            self.command()?;
            self.gap();
            if self.peek() != Some(b'|') || self.peek_at(1) == Some(b'|') {
                return Ok(());
            }
            self.push(Kind::Pipe, 1 + usize::from(self.peek_at(1) == Some(b'&')));
            self.lines()?;
        }
    }

    /// Ends a `{...}`, `(...)`, `$(...)` or a branch, and records whether it needs several lines.
    pub(super) fn close_group(&mut self, open: usize, block: &Block, close: Kind) {
        self.lay_out(open, block, self.keeps_groups);
        self.push(close, 1);
    }

    pub(super) fn lay_out_condition(&mut self, open: usize, block: &Block) {
        if block.leads || block.count > 1 {
            self.mark(open, Token::BROKEN);
        }
    }

    /// Forgets the line break after the last command, which stands where a `;;` is missing.
    pub(super) fn close_up(block: &Block) -> Block {
        Block {
            is_open: block.leads,
            ..*block
        }
    }

    /// Marks the comments right above a keyword that start in its column.
    pub(super) fn dedent_comments(&mut self) {
        let source = self.source;
        let column = |at: usize| at - memrchr(b'\n', &source[..at]).map_or(0, |line| line + 1);
        let keyword = self.at;
        for token in self.list().iter_mut().rev() {
            let is_above = token.kind == Kind::Comment && token.lines > 0;
            if !is_above || column(token.start()) != column(keyword) {
                break;
            }
            token.flags |= Token::DEDENTED;
        }
    }

    pub(super) fn lay_out(&mut self, open: usize, block: &Block, can_be_crowded: bool) {
        let is_crowded = block.count > 1 && !block.has_line_break && can_be_crowded;
        if block.is_open || (block.count > 1 && !is_crowded) {
            self.mark(open, Token::BROKEN);
        }
        if is_crowded {
            self.mark(open, Token::CROWDED);
        }
    }
}
