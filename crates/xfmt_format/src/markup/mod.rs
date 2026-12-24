mod blocks;
mod elements;
mod head;
mod layout;
mod parts;
mod space;
mod svelte;
mod text;
mod verify;
mod vue;

use memchr::memmem;
use xfmt_syntax::{ComponentReader, Dialect, Framework, Malformed};

use self::blocks::Blocks;
use crate::{
    Style, Unformattable, css,
    typescript::{Doc, Fragments, Printer, Script},
};

/// How often the result is laid out again before giving up on it.
const MOST_PASSES: usize = 4;
const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";

/// Formats Svelte and Vue files.
pub(crate) struct Component {
    framework: Framework,
    reader: ComponentReader,
    tools: Tools,
}

/// What formats the parts of a file. Holds only reusable buffers.
struct Tools {
    script: Script,
    sheet: css::Document,
    fragments: Fragments,
    doc: Doc,
    printer: Printer,
}

impl Component {
    pub(crate) fn new(framework: Framework) -> Self {
        Self {
            framework,
            reader: ComponentReader::new(framework),
            tools: Tools {
                script: Script::new(Dialect::TypeScript),
                sheet: css::Document::default(),
                fragments: Fragments::default(),
                doc: Doc::default(),
                printer: Printer::default(),
            },
        }
    }

    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let Some(rest) = source.strip_prefix(BYTE_ORDER_MARK) else {
            return self.file(source, style, out);
        };
        self.file(rest, style, out)
            .map_err(|problem| problem.after(BYTE_ORDER_MARK.len()))?;
        out.splice(0..0, BYTE_ORDER_MARK.iter().copied());
        Ok(())
    }

    /// Formats a file until that changes nothing, because some choices follow the line breaks of
    /// the source.
    fn file(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        self.pass(source, style, out)?;
        if out == source {
            return Ok(());
        }
        self.verify(source, out, style)?;
        let mut next = Vec::with_capacity(out.len());
        for _ in 0..MOST_PASSES {
            next.clear();
            self.pass(out, style, &mut next)
                .map_err(|_| Unformattable {
                    offset: 0,
                    reason: "formatting would break this file",
                })?;
            if next == *out {
                return Ok(());
            }
            self.verify(source, &next, style)?;
            std::mem::swap(out, &mut next);
        }
        Err(Unformattable {
            offset: 0,
            reason: "formatting this file never settles on one layout",
        })
    }

    fn pass(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let (component, markup) = self.reader.read_markup(source).map_err(malformed)?;
        self.tools.doc.start_file(source);
        Blocks {
            source,
            style,
            scripts: component.scripts,
            tools: &mut self.tools,
            out,
            flow: svelte::Flow::default(),
        }
        .write(self.framework, markup)
    }

    fn verify(&mut self, source: &[u8], out: &[u8], style: Style) -> Result<(), Unformattable> {
        let (_, before) = self.reader.read_markup(source).map_err(malformed)?;
        let (_, after) = self.reader.read_markup(out).map_err(|_| Unformattable {
            offset: 0,
            reason: "formatting would break this file",
        })?;
        let fragments = &mut self.tools.fragments;
        let (before, after) = ((source, &before), (out, &after));
        match self.framework {
            Framework::Svelte => verify::same_meaning(before, after, fragments),
            Framework::Vue => {
                vue::same_meaning(before, after, fragments, &mut self.tools.sheet, style)
            }
        }
    }
}

fn malformed(problem: Malformed) -> Unformattable {
    Unformattable {
        offset: problem.offset,
        reason: problem.reason,
    }
}

impl Unformattable {
    fn after(self, start: usize) -> Self {
        Self {
            offset: self.offset + start,
            ..self
        }
    }
}

/// Whether a text holds `</name`, which ends the element of that name.
fn closes(text: &[u8], name: &[u8]) -> bool {
    memmem::find_iter(text, b"</").any(|at| {
        text[at + 2..]
            .get(..name.len())
            .is_some_and(|found| found.eq_ignore_ascii_case(name))
    })
}
