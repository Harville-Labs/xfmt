mod class;
mod expression;
mod fragment;
mod function;
mod jsx;
mod literal;
mod module;
mod object_type;
mod statement;
mod types;

use xfmt_syntax::Dialect;

pub(crate) use self::fragment::{Form, parse_fragment};

use super::{
    lexer::{Lexer, Place},
    node::{Kind as Shape, Links, NONE, Node, Tree},
    pieces::{Kind as Mark, Pieces},
    token::{Comment, Kind, Word},
};
use crate::Unformattable;

const MAX_DEPTH: u32 = 160;
const MAX_LINKS: u32 = 50;

#[derive(Debug, Clone, Copy)]
struct Cover {
    value: u32,
    annotation: u32,
    is_optional: bool,
    is_rest: bool,
}

pub(crate) struct Parser<'a, 't> {
    pub(crate) lexer: Lexer<'a>,
    tree: &'t mut Tree,
    has_types: bool,
    has_jsx: bool,
    depth: u32,
    no_in: bool,
    in_consequent: bool,
    no_conditional_type: bool,
    covers: Vec<Cover>,
}

struct Bookmark {
    place: Place,
    nodes: usize,
    covers: usize,
}

/// Reads the statements from `start` on. Returns the first one, or why they were not understood.
pub(crate) fn parse(
    source: &[u8],
    start: usize,
    dialect: Dialect,
    allows_directives: bool,
    tree: &mut Tree,
    comments: &mut Vec<Comment>,
    pieces: &mut Pieces,
) -> Result<u32, Unformattable> {
    tree.nodes.clear();
    comments.clear();
    pieces.clear();
    let lexer = Lexer::new(
        source,
        std::mem::take(comments),
        std::mem::take(pieces),
        start,
    );
    let mut parser = Parser::new(lexer, tree, dialect);
    parser.bump();
    let first = parser.statements(allows_directives);
    if parser.kind() != Kind::End {
        parser.fail("this token closes nothing");
    }
    *comments = std::mem::take(&mut parser.lexer.comments);
    *pieces = std::mem::take(&mut parser.lexer.pieces);
    match parser.lexer.error {
        Some(error) => Err(error),
        None => Ok(first),
    }
}

impl<'a, 't> Parser<'a, 't> {
    fn new(lexer: Lexer<'a>, tree: &'t mut Tree, dialect: Dialect) -> Self {
        Self {
            lexer,
            tree,
            has_types: dialect != Dialect::JavaScript,
            has_jsx: dialect != Dialect::TypeScript,
            depth: 0,
            no_in: false,
            in_consequent: false,
            no_conditional_type: false,
            covers: Vec::new(),
        }
    }
}

impl Parser<'_, '_> {
    #[inline]
    fn kind(&self) -> Kind {
        self.lexer.token.kind
    }

    fn word(&self) -> Word {
        self.lexer.token.word
    }

    fn start(&self) -> u32 {
        self.lexer.token.start
    }

    fn after_newline(&self) -> bool {
        self.lexer.token.newline
    }

    fn is(&self, kind: Kind) -> bool {
        self.kind() == kind
    }

    fn is_word(&self, word: Word) -> bool {
        self.word() == word
    }

    fn bump(&mut self) {
        self.lexer.next();
    }

    fn eat(&mut self, kind: Kind) -> bool {
        let found = self.is(kind);
        if found {
            self.bump();
        }
        found
    }

    fn eat_word(&mut self, word: Word) -> bool {
        let found = self.is_word(word);
        if found {
            self.bump();
        }
        found
    }

    fn fail(&mut self, reason: &'static str) {
        self.lexer.fail(self.start() as usize, reason);
    }

    fn failed(&self) -> bool {
        self.lexer.error.is_some()
    }

    fn expect(&mut self, kind: Kind) {
        if self.is(kind) {
            self.bump();
            return;
        }
        self.fail(match kind {
            Kind::OpenParen => "expected `(` here",
            Kind::CloseParen => "expected `)` here",
            Kind::OpenBrace => "expected `{` here",
            Kind::CloseBrace => "expected `}` here",
            Kind::CloseBracket => "expected `]` here",
            Kind::Colon => "expected `:` here",
            Kind::Greater => "expected `>` here",
            _ => "a token is missing here",
        });
    }

    /// Marks the place after the last token, where `marks` are optional.
    fn optional(&mut self, kind: Mark, marks: &[u8]) {
        let source = self.lexer.source;
        self.lexer.pieces.optional(kind, source, marks);
    }

    /// Reads items with commas between them, and the closing bracket after them.
    fn items(&mut self, close: Kind, mut read: impl FnMut(&mut Self) -> u32) -> u32 {
        let mut items = Links::new();
        while !self.is(close) && !self.is(Kind::End) {
            let item = read(self);
            items.push(self.tree, item);
            if !self.eat(Kind::Comma) {
                break;
            }
        }
        if items.first != NONE {
            self.optional(Mark::Comma, b",");
        }
        self.expect(close);
        items.first
    }

    fn node(&self, shape: Shape, start: u32) -> Node {
        Node::new(shape, start, self.lexer.previous_end)
    }

    fn leaf(&mut self, shape: Shape) -> u32 {
        let token = self.lexer.token;
        self.bump();
        self.tree.add(Node::new(shape, token.start, token.end))
    }

    fn mark(&self) -> Bookmark {
        Bookmark {
            place: self.lexer.place(),
            nodes: self.tree.nodes.len(),
            covers: self.covers.len(),
        }
    }

    fn reset(&mut self, mark: &Bookmark) {
        self.lexer.go_back(mark.place);
        self.tree.nodes.truncate(mark.nodes);
        self.covers.truncate(mark.covers);
    }

    /// Runs `test` on the tokens ahead, then returns to the current one.
    fn peek(&mut self, test: impl FnOnce(&mut Self) -> bool) -> bool {
        let mark = self.mark();
        self.bump();
        let result = test(self) && !self.failed();
        self.reset(&mark);
        result
    }

    /// Runs `read` and undoes it unless it succeeds.
    fn guess(&mut self, read: impl FnOnce(&mut Self) -> Option<u32>) -> Option<u32> {
        let mark = self.mark();
        let found = read(self).filter(|_| !self.failed());
        if found.is_none() {
            self.reset(&mark);
        }
        found
    }

    /// Runs `read` one level deeper, and gives up on code that is nested too deeply.
    fn nested(&mut self, read: impl FnOnce(&mut Self) -> u32) -> u32 {
        if self.depth >= MAX_DEPTH {
            self.fail("this code is nested too deeply");
            return NONE;
        }
        self.depth += 1;
        let id = read(self);
        self.depth -= 1;
        id
    }

    /// Gives up on a long chain of a kind that is read and written one inside the other.
    fn limit_links(&mut self, count: u32) {
        if count > MAX_LINKS {
            self.fail("this code is nested too deeply");
        }
    }

    fn name(&mut self) -> u32 {
        if !self.is(Kind::Word) {
            self.fail("a name is missing here");
            return NONE;
        }
        self.leaf(Shape::Name)
    }

    fn flag(&mut self, id: u32, flag: u32) {
        if id != NONE {
            self.tree.node(id).flags |= flag;
        }
    }
}
