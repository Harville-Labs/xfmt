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
    /// An expression where an assignment needs no parentheses, as in `@click="a = b"`.
    Action,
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
    /// Parameters without the parentheses around them, as in `#item="{ a }"`.
    Parameters,
    /// Type parameters without the brackets around them.
    TypeParameters,
    Statements,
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
        Form::Expression | Form::Expressions | Form::Action => parser.expression(),
        Form::Pattern => parser.parameter(),
        Form::Declarator => parser.declarator(),
        Form::Declaration => parser.variables(),
        Form::Snippet => parser.snippet(),
        Form::Parameters => parser.bare_list(Shape::Parameters, Parser::parameter),
        Form::TypeParameters => parser.bare_list(Shape::TypeParameters, Parser::type_parameter),
        Form::Statements => parser.bare_block(),
    };
    if parser.kind() != Kind::End || root == NONE {
        parser.fail("this is not a single piece of code");
    }
    *comments = std::mem::take(&mut parser.lexer.comments);
    *pieces = std::mem::take(&mut parser.lexer.pieces);
    parser.lexer.error.map_or(Ok(root), Err)
}

impl Parser<'_, '_> {
    /// Reads a list that ends with the code.
    fn bare_list(&mut self, shape: Shape, read: fn(&mut Self) -> u32) -> u32 {
        let start = self.start();
        let first = self.items(Kind::End, read);
        let mut node = self.node(shape, start);
        node.a = first;
        self.tree.add(node)
    }

    /// Reads statements that have no braces around them.
    fn bare_block(&mut self) -> u32 {
        let start = self.start();
        let first = self.statements(false);
        let mut node = self.node(Shape::Block, start);
        node.a = first;
        self.tree.add(node)
    }

    fn snippet(&mut self) -> u32 {
        let start = self.start();
        let name = self.leaf(Shape::Name);
        let signature = self.signature();
        let mut node = self.node(Shape::MethodSignature, start);
        (node.a, node.b) = (name, signature);
        self.tree.add(node)
    }
}
