mod layout;
mod lexer;
mod node;
mod parse;
mod token;
mod verify;
mod write;

use xfmt_syntax::Dialect;

use self::{
    layout::{Doc, Printer},
    node::Tree,
    token::Comment,
    verify::{Parsed, verify},
    write::{Writer, write_statements},
};
use crate::{Style, Unformattable};

pub(crate) struct Script {
    dialect: Dialect,
    tree: Tree,
    comments: Vec<Comment>,
    doc: Doc,
    printer: Printer,
    formatted_tree: Tree,
    formatted_comments: Vec<Comment>,
    pairs: Vec<(u32, u32)>,
}

impl Script {
    pub(crate) fn new(dialect: Dialect) -> Self {
        Self {
            dialect,
            tree: Tree::default(),
            comments: Vec::new(),
            doc: Doc::default(),
            printer: Printer::default(),
            formatted_tree: Tree::default(),
            formatted_comments: Vec::new(),
            pairs: Vec::new(),
        }
    }

    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let first = parse::parse(source, self.dialect, &mut self.tree, &mut self.comments)?;
        if source.starts_with(b"#!") {
            let end = memchr::memchr(b'\n', source).unwrap_or(source.len());
            out.extend_from_slice(source[..end].trim_ascii_end());
            out.push(b'\n');
            if source[end..]
                .iter()
                .take_while(|byte| byte.is_ascii_whitespace())
                .filter(|&&byte| byte == b'\n')
                .count()
                > 1
            {
                out.push(b'\n');
            }
        }
        let mut writer = Writer::new(
            source,
            &self.tree,
            &self.comments,
            &mut self.doc,
            style,
            self.dialect,
        );
        write_statements(&mut writer, &mut self.printer, first, 0, out);
        if out == source {
            return Ok(());
        }
        self.verify(source, first, out)
    }

    /// Parses the output again and compares it with the source.
    fn verify(&mut self, source: &[u8], first: u32, out: &[u8]) -> Result<(), Unformattable> {
        let formatted = parse::parse(
            out,
            self.dialect,
            &mut self.formatted_tree,
            &mut self.formatted_comments,
        );
        let Ok(formatted) = formatted else {
            return Err(Unformattable {
                offset: 0,
                reason: "formatting would break this file",
            });
        };
        let before = Parsed {
            source,
            tree: &self.tree,
            comments: &self.comments,
            first,
        };
        let after = Parsed {
            source: out,
            tree: &self.formatted_tree,
            comments: &self.formatted_comments,
            first: formatted,
        };
        verify(before, after, &mut self.pairs)
    }
}
