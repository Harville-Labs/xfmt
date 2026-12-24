use std::ops::Range;

use xfmt_syntax::{Framework, Markup, NodeKind, Script};

use super::{
    Tools, closes,
    layout::{Layout, Space},
    parts::{Part, svelte_parts},
    space::keeping_names,
    text::is_blank,
};
use crate::{Style, Unformattable, typescript::Setting};

const USUAL_INDENT: usize = 2;
const STYLE_LANGUAGES: [&[u8]; 3] = [b"css", b"postcss", b"pcss"];

/// Writes the scripts, the markup and the styles of a file, in the order they are in.
pub(super) struct Blocks<'a, 'b> {
    pub(super) source: &'a [u8],
    pub(super) style: Style,
    pub(super) scripts: Vec<Script>,
    pub(super) tools: &'b mut Tools,
    pub(super) out: &'b mut Vec<u8>,
}

impl Blocks<'_, '_> {
    pub(super) fn write(
        mut self,
        framework: Framework,
        markup: Markup,
    ) -> Result<(), Unformattable> {
        match framework {
            Framework::Svelte => self.svelte(markup),
            Framework::Vue => self.vue(&markup),
        }
    }

    fn svelte(&mut self, markup: Markup) -> Result<(), Unformattable> {
        let parts = svelte_parts(self.source, &markup)?;
        let keeping_names = keeping_names(self.source, &markup);
        let nodes = markup.nodes.clone();
        let mut layout_markup = Some(markup);
        for (part, is_apart) in parts {
            if !self.out.is_empty() {
                self.out.push(b'\n');
            }
            if is_apart {
                self.out.push(b'\n');
            }
            let Some(markup) = layout_markup.take() else {
                break;
            };
            let markup = match part {
                Part::Copied(id) => {
                    let node = &nodes[id as usize];
                    self.out
                        .extend_from_slice(&self.source[node.start..node.end]);
                    markup
                }
                Part::Markup(ids) => {
                    self.laid_out(markup, &keeping_names, |layout| layout.part(&ids))?
                }
                Part::Hoisted(id) => {
                    let node = &nodes[id as usize];
                    let name = &self.source[node.name.clone()];
                    if !matches!(name, b"script" | b"style") || node.is_closed {
                        self.laid_out(markup, &keeping_names, |layout| layout.part(&[id]))?
                    } else {
                        let markup = self.laid_out(markup, &keeping_names, |layout| {
                            layout.opening_tag(id);
                        })?;
                        let language = language_of(self.source, &markup, id);
                        self.code(name, language, node.inner.clone())?;
                        self.out.extend_from_slice(b"</");
                        self.out.extend_from_slice(name);
                        self.out.push(b'>');
                        markup
                    }
                }
            };
            layout_markup = Some(markup);
        }
        if !self.out.is_empty() {
            self.out.push(b'\n');
        }
        Ok(())
    }

    /// Writes scripts and styles, and copies the rest.
    fn vue(&mut self, markup: &Markup) -> Result<(), Unformattable> {
        let mut copied = 0;
        for id in markup.children(0) {
            let node = &markup.nodes[id as usize];
            let name = &self.source[node.name.clone()];
            let has_code = node.kind == NodeKind::Element && !node.is_closed;
            if !has_code || !matches!(name, b"script" | b"style") {
                continue;
            }
            self.out
                .extend_from_slice(&self.source[copied..node.inner.start]);
            let language = language_of(self.source, markup, id);
            self.code(name, language, node.inner.clone())?;
            copied = node.inner.end;
        }
        self.out.extend_from_slice(&self.source[copied..]);
        Ok(())
    }

    /// Lays out some markup at the end of the output.
    fn laid_out(
        &mut self,
        markup: Markup,
        keeping_names: &[Vec<u8>],
        write: impl FnOnce(&mut Layout),
    ) -> Result<Markup, Unformattable> {
        let tools = &mut *self.tools;
        tools.doc.clear();
        let mut layout = Layout {
            source: self.source,
            markup,
            doc: &mut tools.doc,
            fragments: &mut tools.fragments,
            style: self.style,
            space: Space::Joined,
            keeping_names,
            depth: 0,
            fault: None,
        };
        write(&mut layout);
        let (markup, fault) = (layout.markup, layout.fault);
        if let Some(fault) = fault {
            return Err(fault);
        }
        let widths = self.style.widths(USUAL_INDENT);
        tools
            .printer
            .print(&mut tools.doc, self.source, widths, self.out);
        let end = self.out.trim_ascii_end().len();
        self.out.truncate(end);
        Ok(markup)
    }

    /// Writes what is inside a script or a style, with the line breaks around it.
    fn code(
        &mut self,
        name: &[u8],
        language: Option<&[u8]>,
        inner: Range<usize>,
    ) -> Result<(), Unformattable> {
        let code = &self.source[inner.clone()];
        let is_script = name == b"script";
        let script = self
            .scripts
            .iter()
            .find(|script| script.start == inner.start);
        let dialect = script.map(|script| script.dialect);
        if is_blank(code) {
            self.out
                .extend_from_slice(if code.is_empty() { b"" } else { b"\n" });
            return Ok(());
        }
        let is_known = if is_script {
            dialect.is_some()
        } else {
            language.is_none_or(|language| STYLE_LANGUAGES.contains(&language))
        };
        if !is_known {
            self.out.extend_from_slice(code);
            return Ok(());
        }
        let start = self.out.len();
        self.out.push(b'\n');
        let written = if let Some(dialect) = dialect {
            let setting = Setting {
                dialect,
                style: self.style,
            };
            self.tools.script.statements(code, 0, setting, self.out)
        } else {
            let mut sheet = Vec::new();
            let written = self.tools.sheet.format(code, self.style, &mut sheet);
            self.out.extend_from_slice(&sheet);
            written
        };
        written.map_err(|problem| problem.after(inner.start))?;
        if closes(&self.out[start..], name) && !closes(code, name) {
            return Err(Unformattable {
                offset: inner.start,
                reason: if is_script {
                    "formatting would end this script early"
                } else {
                    "formatting would end this style early"
                },
            });
        }
        Ok(())
    }
}

/// The value of the `lang` attribute, unless it is missing or empty.
fn language_of<'a>(source: &'a [u8], markup: &Markup, id: u32) -> Option<&'a [u8]> {
    let attributes = markup.attributes_of(&markup.nodes[id as usize]);
    let value = attributes.iter().find_map(|attribute| {
        let is_language = matches!(&source[attribute.name.clone()], b"lang");
        attribute.value.clone().filter(|_| is_language)
    });
    value
        .map(|value| &source[value])
        .filter(|value| !value.is_empty())
}
