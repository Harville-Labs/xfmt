mod tag;
mod tree;

use std::ops::Range;

use memchr::{memchr, memchr2, memmem};

pub use self::tree::{Attribute, AttributeKind, Markup, NO_NODE, Node, NodeKind};
use self::{tag::Tag, tree::Builder};
use super::{Run, Scanner, Span, Unclosed};
use crate::{Dialect, Framework, script};

const VOID_ELEMENTS: &[&[u8]] = &[
    b"area", b"base", b"br", b"col", b"command", b"embed", b"hr", b"img", b"input", b"keygen",
    b"link", b"meta", b"param", b"source", b"track", b"wbr",
];

/// One for the module and one for each instance.
const MOST_SCRIPTS: usize = 2;

/// A top-level script with code in it. The range excludes the tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Script {
    pub dialect: Dialect,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Component {
    pub scripts: Vec<Script>,
    /// Whether markup or styles are in another file, which can use names from the scripts.
    pub has_external_markup: bool,
    /// The attributes that give an element its classes, if the reader was asked for them.
    pub classes: Vec<ClassAttribute>,
    /// What is in the top-level `<style>` elements, if the reader was asked for the classes.
    pub styles: Vec<Range<usize>>,
}

/// An attribute such as `class="a"`, by its places in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassAttribute {
    pub element: Range<usize>,
    pub name: Range<usize>,
    /// Without the quotes around it.
    pub value: Range<usize>,
}

/// Why the markup was not understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Malformed {
    pub offset: usize,
    pub reason: &'static str,
}

/// Finds the scripts in the files of one framework.
#[derive(Debug)]
pub struct ComponentReader {
    framework: Framework,
    scanner: Scanner,
}

impl ComponentReader {
    pub fn new(framework: Framework) -> Self {
        Self {
            framework,
            scanner: Scanner::new(script(Dialect::TypeScript)),
        }
    }

    pub fn read(&self, source: &[u8]) -> Result<Component, Malformed> {
        self.walk(source, false, None).map(|walk| walk.component)
    }

    /// Reads the scripts, and the classes of the elements and the styles too.
    pub fn read_with_classes(&self, source: &[u8]) -> Result<Component, Malformed> {
        self.walk(source, true, None).map(|walk| walk.component)
    }

    /// Reads all of the markup too. Every element needs a closing tag here, unless it can't have
    /// one.
    pub fn read_markup(&self, source: &[u8]) -> Result<(Component, Markup), Malformed> {
        let builder = Builder::new(source.len());
        let walk = self.walk(source, false, Some(builder))?;
        let builder = walk.builder.unwrap_or_else(|| Builder::new(source.len()));
        Ok((walk.component, builder.finish()))
    }

    fn walk<'a>(
        &'a self,
        source: &'a [u8],
        reads_classes: bool,
        builder: Option<Builder>,
    ) -> Result<Walk<'a>, Malformed> {
        let mut walk = Walk {
            framework: self.framework,
            run: Run {
                scanner: &self.scanner,
                source,
                visit: |_| {},
                unclosed: Unclosed::default(),
                string_start: 0,
                jsx_depth: 0,
            },
            source,
            open: Vec::new(),
            has_closed_interpolation: true,
            reads_classes,
            component: Component::default(),
            builder,
        };
        walk.run()?;
        Ok(walk)
    }
}

/// An element, or a block such as `{#if}`, that is not closed yet.
struct Open<'a> {
    name: &'a [u8],
    is_block: bool,
    start: usize,
}

struct Walk<'a> {
    framework: Framework,
    /// Reads the expressions between braces.
    run: Run<'a, fn(Span)>,
    source: &'a [u8],
    open: Vec<Open<'a>>,
    has_closed_interpolation: bool,
    reads_classes: bool,
    component: Component,
    /// Collects the whole tree, if it is wanted.
    builder: Option<Builder>,
}

impl<'a> Walk<'a> {
    fn run(&mut self) -> Result<(), Malformed> {
        let mut at = 0;
        while let Some(offset) = memchr2(b'<', b'{', &self.source[at..]) {
            let start = at + offset;
            at = match (self.source[start], self.framework) {
                (b'<', _) => self.markup(start)?,
                (_, Framework::Svelte) => self.braces(start)?,
                (_, Framework::Vue) => self.interpolation(start),
            };
        }
        match self.open.first() {
            Some(open) => Err(Malformed {
                offset: open.start,
                reason: "this part of the markup is never closed",
            }),
            None => Ok(()),
        }
    }

    fn markup(&mut self, start: usize) -> Result<usize, Malformed> {
        let unclosed = |reason| Malformed {
            offset: start,
            reason,
        };
        match self.run.byte(start + 1) {
            Some(b'!') if self.run.at(start, "<!--") => {
                let end = self.run.find(start + 4, b"-->");
                let end = end.ok_or(unclosed("this comment is never closed"))? + 3;
                self.leaf(NodeKind::Comment, start, end);
                Ok(end)
            }
            Some(b'!' | b'?') => {
                let end = self.run.find(start, b">");
                let end = end.map_or(self.source.len(), |end| end + 1);
                self.leaf(NodeKind::Declaration, start, end);
                Ok(end)
            }
            Some(b'/') if self.starts_name(start + 2) => {
                let name = self.name(start + 2);
                let end = self
                    .run
                    .find(start, b">")
                    .ok_or(unclosed("this tag has no `>`"))?;
                if !self.is_void(name) {
                    self.close(start, end + 1, name, false)?;
                } else if self.builder.is_some() {
                    return Err(unclosed("this closes nothing"));
                }
                Ok(end + 1)
            }
            _ if self.starts_name(start + 1) => self.element(start),
            _ => Ok(start + 1),
        }
    }

    fn leaf(&mut self, kind: NodeKind, start: usize, end: usize) {
        if let Some(builder) = &mut self.builder {
            builder.leaf(kind, start, end);
        }
    }

    fn starts_name(&self, at: usize) -> bool {
        self.run
            .byte(at)
            .is_some_and(|byte| byte.is_ascii_alphabetic())
    }

    fn name(&self, start: usize) -> &'a [u8] {
        let rest = &self.source[start..];
        let length = rest
            .iter()
            .position(|byte| byte.is_ascii_whitespace() || matches!(byte, b'/' | b'>'));
        &rest[..length.unwrap_or(rest.len())]
    }

    fn element(&mut self, start: usize) -> Result<usize, Malformed> {
        let name = self.name(start + 1);
        let is_root = self.open.is_empty();
        let is_static = is_root && matches!(name, b"script" | b"style");
        let has_expressions = self.framework == Framework::Svelte && !is_static;
        let after_name = start + 1 + name.len();
        let tag = Tag::read(
            &mut self.run,
            after_name,
            has_expressions,
            self.reads_classes,
            self.builder.is_some(),
        )
        .ok_or(Malformed {
            offset: start,
            reason: "this tag has no `>`",
        })?;
        if self.reads_classes {
            let element = start + 1..after_name;
            let classes = tag.classes.iter().map(|(name, value)| ClassAttribute {
                element: element.clone(),
                name: name.clone(),
                value: value.clone(),
            });
            self.component.classes.extend(classes);
        }
        self.component.has_external_markup |= is_root && tag.has_source && name != b"script";
        let is_void = self.is_void(name);
        let is_raw = self.is_raw(name, &tag, is_root);
        if let Some(builder) = &mut self.builder {
            builder.element(start, start + 1..after_name, tag.clone(), is_void);
        }
        if tag.is_closed || is_void {
            return Ok(tag.end);
        }
        if !is_raw {
            self.open.push(Open {
                name,
                is_block: false,
                start,
            });
            return Ok(tag.end);
        }
        let (end, after) = self.closing_tag(tag.end, name).ok_or(Malformed {
            offset: start,
            reason: "this element is never closed",
        })?;
        if let Some(builder) = &mut self.builder {
            builder.raw(end, after);
        }
        if self.reads_classes && is_root && name == b"style" {
            self.component.styles.push(tag.end..end);
        }
        let has_code = !self.source[tag.end..end].trim_ascii().is_empty();
        if is_root
            && name == b"script"
            && !tag.has_source
            && has_code
            && let Some(dialect) = tag.dialect()
        {
            if self.component.scripts.len() == MOST_SCRIPTS {
                return Err(Malformed {
                    offset: start,
                    reason: "a component can only have two scripts",
                });
            }
            self.component.scripts.push(Script {
                dialect,
                start: tag.end,
                end,
            });
        }
        Ok(after)
    }

    fn is_void(&self, name: &[u8]) -> bool {
        let is_block = self.framework == Framework::Vue && self.open.is_empty();
        !is_block && VOID_ELEMENTS.contains(&name)
    }

    /// Whether everything up to the closing tag is text.
    fn is_raw(&self, name: &[u8], tag: &Tag, is_root: bool) -> bool {
        let is_other_language =
            name == b"template" && !matches!(tag.language, None | Some(b"html"));
        match self.framework {
            _ if matches!(name, b"script" | b"style" | b"textarea") => true,
            _ if is_root && is_other_language => true,
            Framework::Vue => name == b"title" || is_root && name != b"template",
            Framework::Svelte => false,
        }
    }

    /// Returns where the closing tag starts and ends.
    fn closing_tag(&self, from: usize, name: &[u8]) -> Option<(usize, usize)> {
        let rest = &self.source[from..];
        memmem::find_iter(rest, b"</").find_map(|offset| {
            let after = rest[offset + 2..].get(name.len()..)?;
            if !rest[offset + 2..][..name.len()].eq_ignore_ascii_case(name) {
                return None;
            }
            let start = from + offset;
            let space = after.iter().take_while(|byte| byte.is_ascii_whitespace());
            let space = space.count();
            let is_closed = after.get(space) == Some(&b'>');
            let is_end = is_closed || self.framework == Framework::Vue && space > 0;
            let end = is_end.then(|| memchr(b'>', &after[space..])).flatten()?;
            Some((start, start + 2 + name.len() + space + end + 1))
        })
    }

    fn close(
        &mut self,
        start: usize,
        end: usize,
        name: &[u8],
        is_block: bool,
    ) -> Result<(), Malformed> {
        while let Some(open) = self.open.pop() {
            if open.is_block == is_block && open.name.eq_ignore_ascii_case(name) {
                if let Some(builder) = &mut self.builder {
                    builder.close(start, end);
                }
                return Ok(());
            }
            if self.builder.is_some() {
                return Err(Malformed {
                    offset: open.start,
                    reason: "this has no closing tag",
                });
            }
        }
        Err(Malformed {
            offset: start,
            reason: "this closes nothing",
        })
    }

    fn braces(&mut self, start: usize) -> Result<usize, Malformed> {
        let space = self.source[start + 1..].iter();
        let space = space.take_while(|byte| byte.is_ascii_whitespace()).count();
        let inner = start + 1 + space;
        let starts_comment = self.run.at(inner, "//") || self.run.at(inner, "/*");
        if self.run.byte(inner) == Some(b'/') && !starts_comment {
            let end = self.run.find(inner, b"}").ok_or(Malformed {
                offset: start,
                reason: "this block has no `}`",
            })?;
            let name = self.source[inner + 1..end].trim_ascii();
            self.close(start, end + 1, name, true)?;
            return Ok(end + 1);
        }
        let mark = self.run.byte(inner);
        let name = self.word(inner + 1);
        if mark == Some(b'#') {
            self.open.push(Open {
                name: &self.source[name.clone()],
                is_block: true,
                start,
            });
        }
        let end = self.run.interpolation_end(inner, 1);
        if self.builder.is_some() && self.source.get(end - 1) != Some(&b'}') {
            return Err(Malformed {
                offset: start,
                reason: "this has no `}`",
            });
        }
        let name = match mark {
            Some(b'#' | b'@') => name,
            Some(b':') => self.branch_name(name),
            _ => start + 1..start + 1,
        };
        if let Some(builder) = &mut self.builder {
            match mark {
                Some(b'#') => builder.block(start, name, end),
                Some(b':') => builder.branch(start, name, end)?,
                _ => builder.braced(name, 1, start, end),
            }
        }
        Ok(end)
    }

    /// The letters from `start` on.
    fn word(&self, start: usize) -> Range<usize> {
        let rest = self.source.get(start..).unwrap_or_default();
        let length = rest.iter().take_while(|byte| byte.is_ascii_alphabetic());
        start..start + length.count()
    }

    /// The name of a branch, which is two words for `{:else if a}`.
    fn branch_name(&self, first: Range<usize>) -> Range<usize> {
        let rest = &self.source[first.end..];
        let space = rest.iter().take_while(|byte| byte.is_ascii_whitespace());
        let second = self.word(first.end + space.count());
        if &self.source[first.clone()] == b"else" && &self.source[second.clone()] == b"if" {
            first.start..second.end
        } else {
            first
        }
    }

    fn interpolation(&mut self, start: usize) -> usize {
        if !self.has_closed_interpolation || !self.run.at(start, "{{") {
            return start + 1;
        }
        let end = self.run.find(start + 2, b"}}");
        self.has_closed_interpolation = end.is_some();
        if let (Some(end), Some(builder)) = (end, &mut self.builder) {
            builder.braced(start..start, 2, start, end + 2);
        }
        end.map_or(start + 1, |end| end + 2)
    }
}
