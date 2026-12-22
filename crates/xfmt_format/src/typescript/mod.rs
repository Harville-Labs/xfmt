mod lexer;
mod node;
mod parse;
mod token;

use xfmt_syntax::Dialect;

use self::{node::Tree, token::Comment};
use crate::{Style, Unformattable};

pub(crate) struct Script {
    dialect: Dialect,
    tree: Tree,
    comments: Vec<Comment>,
}

impl Script {
    pub(crate) fn new(dialect: Dialect) -> Self {
        Self {
            dialect,
            tree: Tree::default(),
            comments: Vec::new(),
        }
    }

    pub(crate) fn format(
        &mut self,
        source: &[u8],
        _style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        parse::parse(source, self.dialect, &mut self.tree, &mut self.comments)?;
        out.extend_from_slice(source);
        Ok(())
    }
}
