use std::ops::Range;

use xfmt_syntax::Dialect;

use super::{
    super::{
        lexer::Lexer,
        node::{Kind as Shape, NONE, Tree},
        pieces::Pieces,
        token::{Comment, Kind},
    },
    Parser,
};
use crate::Unformattable;

/// What a piece of code in markup is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    Expression,
    /// Several expressions with commas between them, and no parentheses.
    Expressions,
    /// A name, or the parts to take out of a value.
    Pattern,
    /// `a = b`, as in `{@const a = b}`.
    Declarator,
    /// `const a = b`, without a semicolon.
    Declaration,
    /// `a(b, c)`, as in `{#snippet a(b, c)}`.
    Snippet,
}

/// Reads one piece of code, which must be all there is in `range`.
pub(crate) fn parse_fragment(
    source: &[u8],
    range: Range<usize>,
    form: Form,
    tree: &mut Tree,
    comments: &mut Vec<Comment>,
    pieces: &mut Pieces,
) -> Result<u32, Unformattable> {
    tree.nodes.clear();
    comments.clear();
    pieces.clear();
    let lexer = Lexer::new(
        &source[..range.end],
        std::mem::take(comments),
        std::mem::take(pieces),
        range.start,
    );
    let mut parser = Parser::new(lexer, tree, Dialect::TypeScript);
    parser.bump();
    let root = match form {
        Form::Expression | Form::Expressions => parser.expression(),
        Form::Pattern => parser.parameter(),
        Form::Declarator => parser.declarator(),
        Form::Declaration => parser.variables(),
        Form::Snippet => parser.snippet(),
    };
    if parser.kind() != Kind::End || root == NONE {
        parser.fail("this is not a single piece of code");
    }
    *comments = std::mem::take(&mut parser.lexer.comments);
    *pieces = std::mem::take(&mut parser.lexer.pieces);
    parser.lexer.error.map_or(Ok(root), Err)
}

impl Parser<'_, '_> {
    fn snippet(&mut self) -> u32 {
        let start = self.start();
        let name = self.leaf(Shape::Name);
        let signature = self.signature();
        let mut node = self.node(Shape::MethodSignature, start);
        (node.a, node.b) = (name, signature);
        self.tree.add(node)
    }
}
