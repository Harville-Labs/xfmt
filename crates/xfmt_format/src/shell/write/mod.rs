mod gap;

use super::{
    measure::fits,
    page::Page,
    token::{Kind, Token},
};
use crate::Style;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Commands between two keywords or brackets.
    Block,
    /// Commands joined by `&&`, `||` or `|`.
    Chain,
    /// One command, which gets a frame once it continues on another line.
    Command,
    /// The branches of a `case`.
    Case,
    Array,
    Test,
}

#[derive(Debug, Clone, Copy)]
struct Frame {
    shape: Shape,
    is_broken: bool,
    is_indented: bool,
    /// The line it starts on.
    line: usize,
    is_empty: bool,
}

/// Writes tokens in xfmt's layout.
pub(super) struct Writer<'a> {
    source: &'a [u8],
    tokens: &'a [Token],
    page: Page<'a>,
    keeps_groups: bool,
    frames: Vec<Frame>,
    /// The `&&`, `||` or `|` that the next command comes after.
    operator: Option<usize>,
}

impl<'a> Writer<'a> {
    pub(super) fn new(
        source: &'a [u8],
        tokens: &'a [Token],
        out: &'a mut Vec<u8>,
        style: Style,
    ) -> Self {
        let top = Frame {
            shape: Shape::Block,
            is_broken: true,
            is_indented: false,
            line: 0,
            is_empty: true,
        };
        Self {
            source,
            tokens,
            page: Page::new(source, tokens, out, style),
            keeps_groups: style.hug,
            frames: vec![top],
            operator: None,
        }
    }

    pub(super) fn write(mut self) {
        let mut index = 0;
        while index < self.tokens.len() {
            index = self.token(index);
        }
        self.page.finish();
    }

    /// Writes one token, sometimes with the comment before it, and returns the index of the next.
    fn token(&mut self, index: usize) -> usize {
        let token = self.tokens[index];
        match token.kind {
            Kind::Comment => return self.comment(index),
            Kind::HeredocBody => {
                self.page.body(index);
            }
            Kind::And | Kind::Or if self.top().shape == Shape::Test => self.test_operator(index),
            Kind::And | Kind::Or | Kind::Pipe => self.operator(index),
            Kind::Background => {
                self.page.space();
                self.page.text(&token);
            }
            Kind::Then | Kind::Do => {
                self.header_end(index);
                self.open(index);
            }
            Kind::Elif | Kind::Else => {
                self.close(&token);
                self.keyword(index);
                self.open(index);
            }
            Kind::Fi | Kind::Done | Kind::BraceClose => {
                self.close(&token);
                self.keyword(index);
            }
            Kind::Esac => self.esac(&token),
            Kind::BranchEnd => self.branch_end(&token),
            Kind::SubshellClose | Kind::SubstitutionClose => self.parenthesis_close(index),
            Kind::In => {
                self.page.space();
                self.page.text(&token);
            }
            Kind::ArrayClose => {
                self.pop();
                if token.lines > 0 || self.page.must_break {
                    self.page.new_line(false);
                }
                self.page.text(&token);
            }
            Kind::TestClose => {
                self.pop();
                self.page.separate();
                self.page.text(&token);
            }
            Kind::PatternClose => {
                self.page.text(&token);
                self.pop_to(Shape::Case);
                self.open(index);
            }
            Kind::TestParenthesisClose => {
                if self.page.must_break {
                    self.page.new_line(false);
                }
                self.page.text(&token);
            }
            _ => {
                self.before(index);
                self.page.text(&token);
                self.after(index);
            }
        }
        index + 1
    }

    /// Whether `then` or `do` goes on the line of the condition before it.
    fn joins_header(&self, token: &Token) -> bool {
        let header = self
            .frames
            .iter()
            .rev()
            .find(|frame| frame.shape == Shape::Block);
        let is_split = header.is_some_and(|header| self.page.line > header.line) && token.lines > 0;
        !self.page.must_break && !is_split && !header.is_some_and(|header| header.is_broken)
    }

    /// Writes `then` or `do`.
    fn header_end(&mut self, index: usize) {
        let joins = self.joins_header(&self.tokens[index]);
        self.pop_to(Shape::Block);
        self.pop();
        if !joins {
            self.page.new_line(false);
        }
        self.keyword(index);
    }

    /// Ends the commands before a closing keyword and moves to its line.
    fn close(&mut self, token: &Token) {
        self.pop_to(Shape::Block);
        let block = self.pop();
        if self.page.must_break || block.is_broken {
            self.page.new_line(token.lines > 1 && !self.keeps_groups);
        }
    }

    /// Writes a keyword, after a semicolon unless it starts its line.
    fn keyword(&mut self, index: usize) {
        if !self.page.is_at_line_start() {
            self.semicolon(index);
            self.page.space();
        }
        self.page.text(&self.tokens[index]);
    }

    fn esac(&mut self, token: &Token) {
        self.pop_to(Shape::Case);
        let case = self.pop();
        if self.page.must_break || case.is_broken || token.is_on_new_line() {
            self.page.new_line(token.lines > 1 && !self.keeps_groups);
        } else {
            self.page.space();
        }
        self.page.text(token);
    }

    fn branch_end(&mut self, token: &Token) {
        self.pop_to(Shape::Block);
        if self.page.must_break || self.top().is_broken {
            self.page.new_line(token.lines > 1 && !self.keeps_groups);
        } else {
            self.page.space();
        }
        let branch = self.pop();
        self.top_mut().is_broken |= branch.is_broken;
        self.page.text(token);
    }

    fn parenthesis_close(&mut self, index: usize) {
        self.close(&self.tokens[index]);
        let last = self.tokens[index - 1].kind;
        if !self.page.is_at_line_start() && matches!(last, Kind::SubshellClose | Kind::Arithmetic) {
            self.page.space();
        }
        self.page.text(&self.tokens[index]);
    }

    /// Prepares for what follows a token that opens something.
    fn after(&mut self, index: usize) {
        match self.tokens[index].kind {
            Kind::If
            | Kind::While
            | Kind::Until
            | Kind::BraceOpen
            | Kind::SubshellOpen
            | Kind::SubstitutionOpen => self.open(index),
            Kind::For | Kind::Select => self.push(Shape::Block, false, false),
            Kind::Case => {
                let is_broken = self.tokens[index].has(Token::BROKEN)
                    || (self.keeps_groups && !fits(self.tokens, index, self.page.room()));
                self.push(Shape::Case, is_broken, false);
            }
            Kind::ArrayOpen => self.push(Shape::Array, false, true),
            Kind::TestOpen => self.push(Shape::Test, false, true),
            _ => {}
        }
    }

    fn open(&mut self, index: usize) {
        let token = self.tokens[index];
        let is_broken = token.has(Token::BROKEN)
            || (token.has(Token::CROWDED) && !fits(self.tokens, index, self.page.room()));
        self.push(Shape::Block, is_broken, true);
    }

    /// Writes a comment, and returns the index of the next token to write. A comment between a
    /// condition and its `then` moves behind it.
    fn comment(&mut self, index: usize) -> usize {
        let token = self.tokens[index];
        let is_trailing =
            token.lines == 0 && !self.page.must_break && !self.page.is_at_line_start();
        if !is_trailing {
            if token.lines > 0 && self.operator.is_none() {
                self.end_command();
            }
            if token.has(Token::DEDENTED) {
                self.page.levels.give_up();
            }
            let is_first = self.top().shape != Shape::Command && self.top().is_empty;
            self.mark_filled();
            self.page
                .new_line(token.lines > 1 && !(is_first && self.keeps_groups));
            self.page.text(&token);
            self.page.must_break = true;
            return index + 1;
        }
        let mut next = index + 1;
        if let Some(keyword) = self.tokens.get(next)
            && matches!(keyword.kind, Kind::Then | Kind::Do)
            && !self.page.has_heredocs()
            && self.joins_header(keyword)
        {
            self.token(next);
            next += 1;
        }
        self.page.trailing_comment(&token);
        next
    }

    fn end_command(&mut self) {
        while matches!(self.top().shape, Shape::Chain | Shape::Command) {
            self.pop();
        }
    }

    fn top(&self) -> &Frame {
        &self.frames[self.frames.len() - 1]
    }

    fn top_mut(&mut self) -> &mut Frame {
        let last = self.frames.len() - 1;
        &mut self.frames[last]
    }

    fn mark_filled(&mut self) {
        self.top_mut().is_empty = false;
    }

    fn push(&mut self, shape: Shape, is_broken: bool, is_indented: bool) {
        if is_indented {
            self.page.levels.push();
        }
        self.frames.push(Frame {
            shape,
            is_broken,
            is_indented,
            line: self.page.line,
            is_empty: true,
        });
    }

    fn pop(&mut self) -> Frame {
        let frame = *self.top();
        if self.frames.len() > 1 {
            self.frames.pop();
        }
        if frame.is_indented {
            self.page.levels.pop();
        }
        frame
    }

    fn pop_to(&mut self, shape: Shape) {
        while self.frames.len() > 1 && self.top().shape != shape {
            self.pop();
        }
    }

    fn pop_commands(&mut self) {
        while self.top().shape == Shape::Command {
            self.pop();
        }
    }
}
