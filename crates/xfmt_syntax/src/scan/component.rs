mod tag;

use std::ops::Range;

use memchr::{memchr, memchr2, memmem};

use self::tag::Tag;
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
        self.walk(source, false)
    }

    /// Reads the scripts, and the classes of the elements and the styles too.
    pub fn read_with_classes(&self, source: &[u8]) -> Result<Component, Malformed> {
        self.walk(source, true)
    }

    fn walk(&self, source: &[u8], reads_classes: bool) -> Result<Component, Malformed> {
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
        };
        walk.run()?;
        Ok(walk.component)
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
            Some(b'!') if self.run.at(start, "<!--") => self
                .run
                .find(start + 4, b"-->")
                .map(|end| end + 3)
                .ok_or(unclosed("this comment is never closed")),
            Some(b'!' | b'?') => Ok(self
                .run
                .find(start, b">")
                .map_or(self.source.len(), |end| end + 1)),
            Some(b'/') if self.starts_name(start + 2) => {
                let name = self.name(start + 2);
                let end = self
                    .run
                    .find(start, b">")
                    .ok_or(unclosed("this tag has no `>`"))?;
                if !self.is_void(name) {
                    self.close(start, name, false)?;
                }
                Ok(end + 1)
            }
            _ if self.starts_name(start + 1) => self.element(start),
            _ => Ok(start + 1),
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
        if tag.is_closed || self.is_void(name) {
            return Ok(tag.end);
        }
        if !self.is_raw(name, &tag, is_root) {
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

    fn close(&mut self, start: usize, name: &[u8], is_block: bool) -> Result<(), Malformed> {
        while let Some(open) = self.open.pop() {
            if open.is_block == is_block && open.name.eq_ignore_ascii_case(name) {
                return Ok(());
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
            self.close(start, name, true)?;
            return Ok(end + 1);
        }
        if self.run.byte(inner) == Some(b'#') {
            let rest = &self.source[inner + 1..];
            let length = rest.iter().take_while(|byte| byte.is_ascii_alphabetic());
            self.open.push(Open {
                name: &rest[..length.count()],
                is_block: true,
                start,
            });
        }
        Ok(self.run.interpolation_end(inner, 1))
    }

    fn interpolation(&mut self, start: usize) -> usize {
        if !self.has_closed_interpolation || !self.run.at(start, "{{") {
            return start + 1;
        }
        let end = self.run.find(start + 2, b"}}");
        self.has_closed_interpolation = end.is_some();
        end.map_or(start + 1, |end| end + 2)
    }
}
