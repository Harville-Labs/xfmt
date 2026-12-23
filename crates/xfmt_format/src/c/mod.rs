mod brace;
mod bracket;
mod comments;
mod directive;
mod layout;
mod lex;
mod line;
mod lines;
mod macros;
mod measure;
mod page;
mod parse;
mod regions;
mod requirement;
mod roles;
mod shape;
mod spacing;
mod stars;
mod statement;
mod templates;
mod token;
mod verify;

use comments::Trailing;
use directive::Directives;
use lex::Lexer;
use page::Page;
use parse::{Outline, Parser};
use roles::{Context, Reader};
use token::Token;

use crate::{Style, Unformattable};

const USUAL_INDENT: usize = 4;
const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";

/// Formats C and C++, reusing its buffers between files.
#[derive(Default)]
pub(crate) struct Unit {
    is_cpp: bool,
    tokens: Vec<Token>,
    written: Vec<Token>,
    outline: Outline,
    contexts: Vec<Context>,
    trailing: Vec<Trailing>,
    directives: Directives,
    spare: Vec<u8>,
}

impl Unit {
    pub fn new(is_cpp: bool) -> Self {
        Self {
            is_cpp,
            ..Self::default()
        }
    }

    pub fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let widths = style.widths(USUAL_INDENT);
        self.tokens.clear();
        Lexer::new(source, self.is_cpp).run(&mut self.tokens)?;
        Parser::new(source, &mut self.tokens, &mut self.outline).run()?;
        let (lines, lists) = (&self.outline.lines, &self.outline.lists);
        for line in lines {
            Reader::new(&mut self.tokens, &mut self.contexts, line, self.is_cpp).run();
            measure::measure(source, &mut self.tokens, lines, lists, line, widths.line);
        }
        self.trailing.clear();
        let mut page = Page {
            source,
            tokens: &self.tokens,
            lines,
            lists,
            out,
            trailing: &mut self.trailing,
            directives: &mut self.directives,
            column: 0,
            is_cpp: self.is_cpp,
            widths,
            hug: style.hug,
            pending: None,
            after_comment: false,
            fresh_lines: 0,
            breaks: 0,
        };
        page.document();
        comments::align(
            source,
            &self.tokens,
            &self.trailing,
            widths.line,
            out,
            &mut self.spare,
        );
        if source.starts_with(BYTE_ORDER_MARK) {
            out.splice(0..0, BYTE_ORDER_MARK.iter().copied());
        }
        verify::verify(
            (source, &self.tokens),
            (out, &mut self.written),
            &mut self.directives,
            self.is_cpp,
        )
    }
}
