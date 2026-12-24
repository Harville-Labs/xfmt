use std::ops::Range;

use xfmt_syntax::Dialect;

use super::{
    Setting,
    layout::Doc,
    node::{Kind, Tree},
    parse::{Form, parse_fragment},
    pieces::Pieces,
    token::Comment,
    verify::{Parsed, Work, verify},
    write::Writer,
};
use crate::{Style, Unformattable};

/// How a piece of code is written, apart from the style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Manner {
    pub(crate) form: Form,
    /// The quote that strings get when they hold none.
    pub(crate) quote: u8,
    /// Whether the code never breaks into several lines.
    pub(crate) is_flat: bool,
}

/// Writes the pieces of code in markup into the document of the markup.
#[derive(Default)]
pub(crate) struct Fragments {
    before: Fragment,
    after: Fragment,
    work: Work,
}

#[derive(Default)]
struct Fragment {
    tree: Tree,
    comments: Vec<Comment>,
    pieces: Pieces,
}

impl Fragment {
    fn parse<'a>(
        &'a mut self,
        source: &'a [u8],
        range: Range<usize>,
        form: Form,
    ) -> Result<Parsed<'a>, Unformattable> {
        let first = parse_fragment(
            source,
            range,
            form,
            &mut self.tree,
            &mut self.comments,
            &mut self.pieces,
        )?;
        Ok(Parsed {
            source,
            tree: &self.tree,
            comments: &self.comments,
            first,
        })
    }
}

impl Fragments {
    /// Adds the code in `range` to `doc`. Returns what the code is, or `None` if it could not be
    /// understood, which leaves the document as it was.
    pub(crate) fn write(
        &mut self,
        source: &[u8],
        range: Range<usize>,
        manner: Manner,
        style: Style,
        doc: &mut Doc,
    ) -> Option<Kind> {
        let code = self.before.parse(source, range, manner.form).ok()?;
        let root = code.tree.get(code.first);
        let is_outside = |comment: &Comment| comment.start < root.start || comment.end > root.end;
        let is_line = |comment: &Comment| manner.is_flat && !comment.is_block;
        if code
            .comments
            .iter()
            .any(|comment| is_outside(comment) || is_line(comment))
        {
            return None;
        }
        let mark = doc.mark();
        let setting = Setting {
            dialect: Dialect::TypeScript,
            style,
        };
        let mut writer = Writer::embedded(source, code.tree, code.comments, doc, setting);
        writer.quote = manner.quote;
        writer.fragment(code.first, manner.form);
        let is_complete =
            writer.too_deep_at.is_none() && writer.next_comment == code.comments.len();
        if !is_complete {
            doc.reset(mark);
            return None;
        }
        if manner.is_flat {
            doc.flatten(&mark);
        }
        Some(root.kind)
    }

    /// What the code in `range` is, if it can be understood.
    pub(crate) fn kind(&mut self, source: &[u8], range: Range<usize>, form: Form) -> Option<Kind> {
        let code = self.before.parse(source, range, form).ok()?;
        Some(code.tree.get(code.first).kind)
    }

    /// How many items the list in `range` has, if it can be understood.
    pub(crate) fn count(
        &mut self,
        source: &[u8],
        range: Range<usize>,
        form: Form,
    ) -> Option<usize> {
        let code = self.before.parse(source, range, form).ok()?;
        Some(code.tree.count(code.tree.get(code.first).a))
    }

    /// Checks that two pieces of code mean the same. Code that is not understood must be equal.
    pub(crate) fn compare(
        &mut self,
        (before, old): (&[u8], Range<usize>),
        (after, new): (&[u8], Range<usize>),
        form: Form,
    ) -> Result<(), Unformattable> {
        let (old_text, new_text) = (&before[old.clone()], &after[new.clone()]);
        if old_text.trim_ascii() == new_text.trim_ascii() {
            return Ok(());
        }
        let fault = Unformattable {
            offset: old.start,
            reason: "formatting would change what this code means",
        };
        let (Ok(old), Ok(new)) = (
            self.before.parse(before, old, form),
            self.after.parse(after, new, form),
        ) else {
            return Err(fault);
        };
        verify(old, new, &mut self.work).map(|_| ())
    }
}
