use std::ops::Range;

use memchr::{memchr, memchr2};

use super::{
    super::{Run, Span},
    tree::{Attribute, AttributeKind},
};
use crate::Dialect;

/// The attributes of an opening tag that decide what is in the element.
#[derive(Debug, Default, Clone)]
pub(super) struct Tag<'a> {
    pub(super) language: Option<&'a [u8]>,
    kind: Option<&'a [u8]>,
    pub(super) has_source: bool,
    pub(super) is_closed: bool,
    /// The names and values of the attributes that hold classes, if they are wanted.
    pub(super) classes: Vec<(Range<usize>, Range<usize>)>,
    reads_classes: bool,
    /// The attributes and the expressions in their values, if they are wanted.
    pub(super) attributes: Vec<Attribute>,
    pub(super) expressions: Vec<Range<usize>>,
    reads_attributes: bool,
    /// Where the tag ends, after its `>`.
    pub(super) end: usize,
}

impl<'a> Tag<'a> {
    /// Reads from the end of the tag's name on. Returns `None` if the tag never ends.
    pub(super) fn read<V: FnMut(Span)>(
        run: &mut Run<'a, V>,
        from: usize,
        has_expressions: bool,
        reads_classes: bool,
        reads_attributes: bool,
    ) -> Option<Self> {
        let mut tag = Self {
            reads_classes,
            reads_attributes,
            ..Self::default()
        };
        let mut at = from;
        loop {
            let next = run.byte(at + 1);
            let start = at;
            let mut kind = None;
            at = match run.byte(at)? {
                b'>' => {
                    tag.end = at + 1;
                    return Some(tag);
                }
                b'/' if next == Some(b'>') => {
                    tag.is_closed = true;
                    at + 1
                }
                b'/' if has_expressions && next == Some(b'/') => {
                    kind = Some(AttributeKind::Comment);
                    run.line_end(at)
                }
                b'/' if has_expressions && next == Some(b'*') => {
                    kind = Some(AttributeKind::Comment);
                    run.find(at + 2, b"*/")? + 2
                }
                b'{' if has_expressions => {
                    kind = Some(AttributeKind::Braced);
                    run.interpolation_end(at + 1, 1)
                }
                byte if byte.is_ascii_whitespace() || byte == b'/' => at + 1,
                _ => tag.attribute(run, at, has_expressions)?,
            };
            if let Some(kind) = kind
                && reads_attributes
            {
                tag.attributes.push(Attribute {
                    kind,
                    start,
                    end: at,
                    name: start..start,
                    value: None,
                    quote: None,
                    expressions: 0..0,
                });
            }
        }
    }

    fn attribute<V: FnMut(Span)>(
        &mut self,
        run: &mut Run<'a, V>,
        start: usize,
        has_expressions: bool,
    ) -> Option<usize> {
        let source = run.source;
        let is_end = |byte: &u8| byte.is_ascii_whitespace() || matches!(byte, b'/' | b'>' | b'=');
        let length = source[start + 1..].iter().position(is_end)? + 1;
        let name = &source[start..start + length];
        let equals = start + length + space_length(&source[start + length..]);
        let mut value = None;
        let mut value_range = equals..equals;
        let mut end = start + length;
        let mut quote_mark = None;
        let first_expression = self.expressions.len();
        if run.byte(equals) == Some(b'=') {
            let from = equals + 1 + space_length(&source[equals + 1..]);
            let reads = self.reads_attributes;
            let expressions = &mut self.expressions;
            end = value_end(run, from, has_expressions, |expression| {
                if reads {
                    expressions.push(expression);
                }
            })?;
            let text = &source[from..end];
            let is_quoted = matches!(text.first(), Some(b'"' | b'\''));
            quote_mark = text.first().copied().filter(|_| is_quoted);
            let quote = usize::from(is_quoted);
            value_range = from + quote..end - quote;
            value = Some(if is_quoted {
                &text[1..text.len() - 1]
            } else {
                text
            });
        }
        if self.reads_classes && holds_classes(name) {
            self.classes
                .push((start..start + length, value_range.clone()));
        }
        if self.reads_attributes {
            self.attributes.push(Attribute {
                kind: AttributeKind::Named,
                start,
                end,
                name: start..start + length,
                value: value.is_some().then(|| value_range.clone()),
                quote: quote_mark,
                expressions: first_expression..self.expressions.len(),
            });
        }
        match name {
            b"lang" => self.language = value,
            b"type" => self.kind = value,
            b"src" => self.has_source = true,
            _ => {}
        }
        Some(end)
    }

    /// The dialect of a script with this tag, or `None` for any other language.
    pub(super) fn dialect(&self) -> Option<Dialect> {
        match self.language.or(self.kind).unwrap_or_default() {
            b""
            | b"js"
            | b"jsx"
            | b"javascript"
            | b"module"
            | b"text/javascript"
            | b"application/javascript"
            | b"text/babel" => Some(Dialect::JavaScript),
            b"ts" | b"typescript" | b"text/typescript" | b"application/typescript" => {
                Some(Dialect::TypeScript)
            }
            b"tsx" => Some(Dialect::Tsx),
            _ => None,
        }
    }
}

/// Whether the value of an attribute is a list of classes, going by its name.
fn holds_classes(name: &[u8]) -> bool {
    let name = name.to_ascii_lowercase();
    let endings: [&[u8]; 4] = [b"class", b"classes", b"classname", b"classnames"];
    name.starts_with(b"class:") || endings.iter().any(|ending| name.ends_with(ending))
}

fn value_end<V: FnMut(Span)>(
    run: &mut Run<V>,
    from: usize,
    has_expressions: bool,
    mut visit: impl FnMut(Range<usize>),
) -> Option<usize> {
    let quote = run.byte(from).filter(|byte| matches!(byte, b'"' | b'\''));
    let mut at = from + usize::from(quote.is_some());
    loop {
        let rest = run.source.get(at..)?;
        let offset = match quote {
            Some(quote) if has_expressions => memchr2(quote, b'{', rest),
            Some(quote) => memchr(quote, rest),
            None => rest.iter().enumerate().position(|(index, byte)| {
                byte.is_ascii_whitespace()
                    || *byte == b'>'
                    || has_expressions && (*byte == b'{' || rest[index..].starts_with(b"/>"))
            }),
        };
        at += offset?;
        if run.source[at] == b'{' {
            let start = at;
            at = run.interpolation_end(at + 1, 1);
            visit(start..at);
        } else {
            return Some(at + usize::from(quote.is_some()));
        }
    }
}

fn space_length(text: &[u8]) -> usize {
    text.iter()
        .take_while(|byte| byte.is_ascii_whitespace())
        .count()
}
