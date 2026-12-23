//! Writes a tree the way gofmt does, with marks for `align` to turn into columns. The spaces and
//! line breaks before a token wait in a buffer, so that comments can go between them.

mod binary;
mod blanks;
mod block;
mod build;
mod comment;
mod declaration;
mod expression;
mod fields;
mod list;
mod output;
mod signature;
mod size;
mod statement;

use blanks::{Blank, Blanks};
pub(super) use {expression::canonical_number, output::VERBATIM};

use super::{
    document::Document,
    lex::Lexed,
    token::Kind,
    tree::{At, Id, Tree},
};

/// How many line breaks in a row survive.
const MAX_BREAKS: u32 = 2;

/// A place in the source. The line counts from 1, and is 0 for a place that isn't known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Position {
    offset: u32,
    line: u32,
    column: u32,
}

const START: Position = Position {
    offset: 0,
    line: 1,
    column: 1,
};

/// The end of the file, which every comment stands before.
const END: Position = Position {
    offset: u32::MAX,
    line: u32::MAX,
    column: 0,
};

/// Everything that measuring a node has to put back.
#[derive(Clone, Copy)]
struct State {
    indent: i32,
    /// How many composite literals this is inside of.
    level: u32,
    keeps_blank: bool,
    keeps_break: bool,
    ends_alignment: bool,
    /// Whether a line break here would end the statement.
    ends_statement: bool,
    /// The last thing written, or `None` for a blank.
    last: Kind,
    /// The bracket that was just opened, if nothing but blanks followed it.
    opened: Kind,
    blanks: Blanks,
    /// Where the source is that is being written.
    position: Position,
    /// `position` after the last token or comment.
    written: Position,
    line: u32,
    column: u32,
    /// The next group of comments, and where it stands.
    group: usize,
    comment: u32,
    comment_breaks: bool,
    /// Which of `starts` gets the line of the next token.
    start: Option<usize>,
    /// The size so far and its limit, while measuring.
    measured: Option<(u32, u32)>,
}

const FRESH: State = State {
    indent: 0,
    level: 0,
    keeps_blank: false,
    keeps_break: false,
    ends_alignment: false,
    ends_statement: false,
    last: Kind::None,
    opened: Kind::None,
    blanks: Blanks::EMPTY,
    position: START,
    written: Position {
        offset: 0,
        line: 0,
        column: 0,
    },
    line: 1,
    column: 1,
    group: 0,
    comment: u32::MAX,
    comment_breaks: false,
    start: None,
    measured: None,
};

/// Buffers that are used again for the next file.
#[derive(Default)]
pub(super) struct Buffers {
    pub(super) output: Vec<u8>,
    /// The size of each node plus one, once it is known.
    sizes: Vec<u32>,
    starts: Vec<u32>,
    document: Document,
    /// Where the `//go:build` and `// +build` lines start in the output.
    build: Vec<usize>,
    old_build: Vec<usize>,
}

pub(super) struct Printer<'a> {
    source: &'a str,
    lexed: &'a Lexed,
    tree: &'a Tree,
    buffers: &'a mut Buffers,
    state: State,
}

impl<'a> Printer<'a> {
    pub(super) fn new(
        source: &'a str,
        lexed: &'a Lexed,
        tree: &'a Tree,
        buffers: &'a mut Buffers,
    ) -> Self {
        buffers.output.clear();
        buffers.sizes.clear();
        buffers.sizes.resize(tree.entries.len(), 0);
        buffers.starts.clear();
        buffers.build.clear();
        buffers.old_build.clear();
        Self {
            source,
            lexed,
            tree,
            buffers,
            state: FRESH,
        }
    }

    pub(super) fn print(mut self) {
        self.next_group();
        self.file();
        self.state.ends_statement = false;
        self.flush(END, Kind::End);
        self.fix_build_lines();
    }

    fn position(&self, at: At) -> Position {
        let token = self.lexed.tokens[at.index()];
        self.position_on(token.start, token.line)
    }

    fn position_on(&self, offset: u32, line: u32) -> Position {
        let start = self.lexed.lines[line.max(1) as usize - 1];
        Position {
            offset,
            line,
            column: offset - start + 1,
        }
    }

    fn position_of(&self, offset: u32) -> Position {
        self.position_on(offset, self.lexed.line_of(offset))
    }

    fn text_of(&self, at: At) -> &'a str {
        let token = self.lexed.tokens[at.index()];
        &self.source[token.start as usize..token.end as usize]
    }

    fn kind_of(&self, at: At) -> Kind {
        self.lexed.tokens[at.index()].kind
    }

    fn line_of(&self, at: At) -> u32 {
        self.lexed.tokens[at.index()].line
    }

    /// The line that a node starts on.
    fn first_line(&self, id: Id) -> u32 {
        self.line_of(self.tree.first(id))
    }

    /// The line that a node ends on.
    fn last_line(&self, id: Id) -> u32 {
        let last = self.tree.last(id);
        let line = self.line_of(last);
        if self.kind_of(last) != Kind::Text {
            return line;
        }
        let text = self.text_of(last).as_bytes();
        if text[0] != b'`' {
            return line;
        }
        line + memchr::memchr_iter(b'\n', text).count() as u32
    }

    /// Says where in the source the next token stands.
    fn place(&mut self, at: At) {
        self.state.position = self.position(at);
    }

    fn blank(&mut self, blank: Blank) {
        self.note_opened();
        if self.state.blanks.is_full() {
            self.write_blanks(self.state.blanks.len());
        }
        self.state.blanks.push(blank);
        if matches!(blank, Blank::Line | Blank::Section) {
            self.state.ends_statement = false;
        }
        self.state.last = Kind::None;
    }

    fn space(&mut self) {
        self.blank(Blank::Space);
    }

    fn note_opened(&mut self) {
        match self.state.last {
            Kind::None => {}
            Kind::OpenParenthesis | Kind::OpenBracket => self.state.opened = self.state.last,
            _ => self.state.opened = Kind::None,
        }
    }

    /// Writes a token from the source without saying where it stands.
    fn token(&mut self, at: At) {
        self.symbol(self.kind_of(at), self.text_of(at));
    }

    /// Writes a token from the source.
    fn placed(&mut self, at: At) {
        self.place(at);
        self.token(at);
    }

    fn symbol(&mut self, kind: Kind, text: &str) {
        if joins(self.state.last, text) {
            self.space();
        }
        self.note_opened();
        let next = self.state.position;
        self.state.last = kind;
        let (has_break, dropped_section) = self.flush(next, kind);
        let mut ends_statement = kind.ends_statement();
        if !self.state.ends_statement {
            let mut breaks = next
                .line
                .saturating_sub(self.state.position.line)
                .min(MAX_BREAKS);
            if has_break && breaks == MAX_BREAKS {
                breaks -= 1;
            }
            if breaks > 0 {
                self.write_byte(if dropped_section { b'\x0c' } else { b'\n' }, breaks);
                ends_statement = false;
            }
        }
        if let Some(start) = self.state.start.take() {
            self.buffers.starts[start] = self.state.line;
        }
        let is_literal = matches!(kind, Kind::Text | Kind::Character);
        self.write_text(next, text, is_literal);
        self.state.ends_statement = ends_statement;
    }

    fn comma(&mut self) {
        self.symbol(Kind::Comma, ",");
    }

    /// Writes the comments and blanks before the next token. Returns whether that wrote a line
    /// break, and whether it dropped one that starts a section.
    fn flush(&mut self, next: Position, kind: Kind) -> (bool, bool) {
        if self.has_comment_before(next) {
            return self.write_comments(next, kind);
        }
        self.write_blanks(self.state.blanks.len());
        (false, false)
    }

    /// Breaks the line as often as the source does before `line`, but at least `least` times. The
    /// first break ends the columns above if `is_section`. Returns the number of breaks, which is
    /// more than one if the columns end.
    fn break_line(&mut self, line: u32, least: u32, blank: Option<Blank>, is_section: bool) -> u32 {
        let gap = line.saturating_sub(self.state.position.line);
        let mut left = gap.min(MAX_BREAKS).max(least);
        if left == 0 {
            return 0;
        }
        if let Some(blank) = blank {
            self.blank(blank);
        }
        let mut breaks = 0;
        if is_section {
            self.blank(Blank::Section);
            left -= 1;
            breaks = 2;
        }
        for _ in 0..left {
            self.blank(Blank::Line);
        }
        breaks + left
    }

    /// Whether the last item, whose start `starts` holds, took more than one line.
    fn is_multiline(&self, slot: usize) -> bool {
        self.state.line > self.buffers.starts[slot]
    }

    /// Reserves a slot for the lines that the items of a list start on.
    fn open_slot(&mut self) -> usize {
        self.buffers.starts.push(0);
        self.buffers.starts.len() - 1
    }

    fn close_slot(&mut self) {
        self.buffers.starts.pop();
    }
}

/// Whether a token would read as another one if `text` followed it without a space.
fn joins(last: Kind, text: &str) -> bool {
    let next = text.as_bytes()[0];
    match last {
        Kind::Integer => next == b'.',
        Kind::Plus => next == b'+',
        Kind::Minus => next == b'-',
        Kind::Slash => next == b'*',
        Kind::Less => matches!(next, b'-' | b'<'),
        Kind::And => matches!(next, b'&' | b'^'),
        _ => false,
    }
}
