mod follow;
mod layout;
mod lexer;
mod node;
mod parse;
mod pieces;
mod token;
mod verify;
mod write;

use xfmt_syntax::Dialect;

use self::{
    follow::follows,
    layout::{Doc, Printer},
    node::{Kind, NONE, Tree},
    pieces::Pieces,
    token::Comment,
    verify::{Parsed, Work, verify},
    write::Writer,
};
use crate::{Style, Unformattable};

/// How often the result of a statement is laid out again before giving up on it.
const MOST_PASSES: usize = 4;
const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";

/// Everything that decides a layout, other than the code.
#[derive(Clone, Copy)]
pub(crate) struct Setting {
    pub(crate) dialect: Dialect,
    pub(crate) style: Style,
    pub(crate) indent: usize,
}

pub(crate) struct Script {
    dialect: Dialect,
    tree: Tree,
    comments: Vec<Comment>,
    pieces: Pieces,
    doc: Doc,
    printer: Printer,
    check: Check,
}

/// Reads formatted statements again.
#[derive(Default)]
struct Check {
    tree: Tree,
    comments: Vec<Comment>,
    pieces: Pieces,
    doc: Doc,
    printer: Printer,
    work: Work,
    text: Vec<u8>,
}

impl Script {
    pub(crate) fn new(dialect: Dialect) -> Self {
        Self {
            dialect,
            tree: Tree::default(),
            comments: Vec::new(),
            pieces: Pieces::default(),
            doc: Doc::default(),
            printer: Printer::default(),
            check: Check::default(),
        }
    }

    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let start = write_start(source, out);
        let setting = Setting {
            dialect: self.dialect,
            style,
            indent: 0,
        };
        self.statements(source, start, setting, out)
    }

    /// Formats the statements from `start` on and adds them to `out`.
    pub(crate) fn statements(
        &mut self,
        source: &[u8],
        start: usize,
        setting: Setting,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let first = parse::parse(
            source,
            start,
            setting.dialect,
            true,
            &mut self.tree,
            &mut self.comments,
            &mut self.pieces,
        )?;
        let (tree, comments) = (&self.tree, self.comments.as_slice());
        let mut writer = Writer::new(
            source,
            tree,
            comments,
            &mut self.doc,
            setting.style,
            setting.dialect,
        );
        let end = source.len() as u32;
        let start_of = |id: u32| if id == NONE { end } else { tree.get(id).start };
        let mut at = first;
        let mut piece = 0;
        while at != NONE || writer.has_comment_before(end) {
            let node = tree.get(at);
            let source_start = writer.next_position(start_of(at));
            if at != first && writer.is_blank_before(source_start) {
                out.push(b'\n');
            }
            let (out_start, first_comment) = (out.len(), writer.next_comment);
            writer.top_level_statement(at, start_of(node.next));
            if let Some(offset) = writer.too_deep_at {
                return Err(Unformattable {
                    offset: offset as usize,
                    reason: "this code is nested too deeply",
                });
            }
            self.printer.print(writer.doc, source, setting.indent, out);
            let statement = Parsed {
                source,
                tree,
                comments: &comments[first_comment..writer.next_comment],
                first: at,
            };
            let pieces = self
                .pieces
                .between(&mut piece, source_start, statement.end());
            if !follows(source, pieces, &out[out_start..]) {
                self.check.settle(statement, setting, out_start, out)?;
            }
            out.push(b'\n');
            at = node.next;
        }
        Ok(())
    }
}

impl Check {
    /// Checks the statement at the end of the output, and lays it out again until that changes
    /// nothing, because some choices follow the line breaks of the source.
    fn settle(
        &mut self,
        statement: Parsed,
        setting: Setting,
        start: usize,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let fault = |reason| Unformattable {
            offset: statement.start(),
            reason,
        };
        let is_directive = statement.tree.is(statement.first, Kind::Directive);
        for _ in 0..MOST_PASSES {
            let text = &out[start..];
            let first = parse::parse(
                text,
                0,
                setting.dialect,
                is_directive,
                &mut self.tree,
                &mut self.comments,
                &mut self.pieces,
            )
            .map_err(|_| fault("formatting would break this code"))?;
            let formatted = Parsed {
                source: text,
                tree: &self.tree,
                comments: &self.comments,
                first,
            };
            if verify(statement, formatted, &mut self.work)? {
                return Ok(());
            }
            let mut writer = Writer::new(
                text,
                &self.tree,
                &self.comments,
                &mut self.doc,
                setting.style,
                setting.dialect,
            );
            writer.top_level_statement(first, text.len() as u32);
            if writer.too_deep_at.is_some() {
                return Err(fault("this code is nested too deeply"));
            }
            self.text.clear();
            self.printer
                .print(writer.doc, text, setting.indent, &mut self.text);
            if self.text == text {
                return Ok(());
            }
            out.truncate(start);
            out.extend_from_slice(&self.text);
        }
        Err(fault("formatting this code never settles on one layout"))
    }
}

/// Writes a byte order mark and the `#!` line, if there are any. Returns where the code starts.
fn write_start(source: &[u8], out: &mut Vec<u8>) -> usize {
    if source.starts_with(BYTE_ORDER_MARK) {
        out.extend_from_slice(BYTE_ORDER_MARK);
        return BYTE_ORDER_MARK.len();
    }
    if !source.starts_with(b"#!") {
        return 0;
    }
    let end = memchr::memchr(b'\n', source).unwrap_or(source.len());
    out.extend_from_slice(source[..end].trim_ascii_end());
    out.push(b'\n');
    let space = source[end..]
        .iter()
        .take_while(|byte| byte.is_ascii_whitespace());
    if space.filter(|&&byte| byte == b'\n').count() > 1 {
        out.push(b'\n');
    }
    end
}
