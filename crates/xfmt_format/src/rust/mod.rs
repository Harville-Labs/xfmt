//! Lays out Rust the way rustfmt does for the 2024 style, and hugs brackets like the rest of
//! xfmt.

mod area;
mod arm;
mod attribute;
mod block;
mod chain;
mod closure;
mod comment;
mod control;
mod edits;
mod expression;
mod fields;
mod function;
mod implementation;
mod import;
mod item;
mod kind;
mod lex;
mod list;
mod macro_call;
mod memory;
mod moved;
mod order;
mod overflow;
mod pair;
mod parse;
mod structure;
mod token;
mod tree;
mod types;
mod verify;
mod widths;
mod words;
mod writer;

use crate::{Style, Unformattable};

const USUAL_INDENT: usize = 4;

#[derive(Default)]
pub(crate) struct File {
    tokens: Vec<token::Token>,
    comments: Vec<token::Comment>,
    tree: tree::Tree,
    waiting: Vec<tree::Id>,
}

impl File {
    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let limits = widths::Limits::new(style.widths(USUAL_INDENT));
        lex::lex(source, &mut self.tokens, &mut self.comments)?;
        let mut parser = parse::Parser::new(
            source,
            &mut self.tokens,
            &mut self.tree,
            &mut self.waiting,
            limits,
        );
        let root = parser.file()?;
        let taken = std::mem::take(out);
        let mut writer = writer::Writer::new(
            source,
            &self.tokens,
            &self.comments,
            &self.tree,
            limits,
            taken,
        );
        writer.file(root);
        let mut moved = std::mem::take(&mut writer.moved);
        *out = writer.out;
        moved.sort_unstable_by_key(|run| (run.0, std::cmp::Reverse(run.1)));
        moved.dedup();
        let verifier = verify::Verifier {
            source,
            tokens: &self.tokens,
            comments: &self.comments,
            moved: &moved,
            text: out,
        };
        verifier.check()
    }
}
