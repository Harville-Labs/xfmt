use std::ops::Range;

use memchr::memchr;
use xfmt_syntax::{Attribute, AttributeKind};

use super::super::{
    layout::Layout,
    text::{is_blank, without_start},
};
use crate::typescript::{Form, Group};

const SHORT_DIRECTIVES: [&[u8]; 4] = [b"bind:", b"class:", b"let:", b"style:"];

impl Layout<'_> {
    pub(super) fn attribute(&mut self, attribute: &Attribute, is_html: bool) {
        match attribute.kind {
            AttributeKind::Comment => {
                let range = attribute.start..attribute.end;
                let text = self.slice(&range).trim_ascii_end();
                self.copy(range.start..range.start + text.len());
            }
            AttributeKind::Braced => self.braced(attribute),
            AttributeKind::Named => self.named(attribute, is_html),
        }
    }

    /// Writes `{a}`, `{...a}` or `{@attach a}`.
    fn braced(&mut self, attribute: &Attribute) {
        let inner = without_start(self.source, attribute.start + 1..attribute.end - 1);
        let text = self.slice(&inner);
        let mark = [&b"..."[..], b"@attach"]
            .into_iter()
            .find(|mark| text.starts_with(mark))
            .map_or(0, <[u8]>::len);
        self.word("{");
        self.copy(inner.start..inner.start + mark);
        if mark > b"...".len() {
            self.word(" ");
        }
        self.code(inner.start + mark..inner.end, Form::Expression, b'"');
        self.word("}");
    }

    fn named(&mut self, attribute: &Attribute, is_html: bool) {
        let name = self.slice(&attribute.name);
        let Some(value) = attribute.value.clone() else {
            return self.copy(attribute.name.clone());
        };
        let expressions = self.markup.expressions[attribute.expressions.clone()].to_vec();
        if expressions.first() == Some(&value) {
            return self.lone_expression(attribute, value);
        }
        self.copy(attribute.name.clone());
        self.word("=");
        let has_double_quote =
            value_texts(&value, &expressions).any(|text| memchr(b'"', self.slice(&text)).is_some());
        if has_double_quote {
            return self.copy(attribute.name.end + 1..attribute.end);
        }
        self.word("\"");
        let is_class = is_html && name == b"class";
        let mut expressions = expressions.iter();
        for text in value_texts(&value, expressions.as_slice()) {
            if is_class {
                self.class_text(text.clone(), text.end == value.end);
            } else {
                self.copy(text.clone());
            }
            if let Some(expression) = expressions.next() {
                self.word("{");
                self.code(
                    expression.start + 1..expression.end - 1,
                    Form::Expression,
                    b'\'',
                );
                self.word("}");
            }
        }
        self.word("\"");
    }

    fn lone_expression(&mut self, attribute: &Attribute, value: Range<usize>) {
        let name = self.slice(&attribute.name);
        let inner = without_start(self.source, value.start + 1..value.end - 1);
        let code = self.slice(&inner).trim_ascii_end();
        let directive = SHORT_DIRECTIVES
            .into_iter()
            .find(|start| name.starts_with(start));
        let is_binding = name.starts_with(b"bind:");
        if directive.is_some_and(|directive| {
            let bound = &name[directive.len()..];
            bound.split(|&byte| byte == b'|').next() == Some(code)
        }) {
            return self.copy(attribute.name.clone());
        }
        if name != code {
            self.copy(attribute.name.clone());
            self.word("=");
        }
        self.word("{");
        if is_binding {
            self.group(Group::Fits, |layout| {
                layout.indented(|layout| {
                    layout.soft_line();
                    layout.group(Group::Fits, |layout| {
                        layout.code(inner, Form::Expressions, b'"');
                    });
                });
                layout.soft_line();
            });
        } else {
            self.code(inner, Form::Expression, b'"');
        }
        self.word("}");
    }

    /// Writes names of classes with one space between them, and keeps the lines they are on.
    fn class_text(&mut self, range: Range<usize>, is_last: bool) {
        let mut start = range.start;
        let mut is_first = true;
        while start < range.end || is_first {
            let rest = &self.source[start..range.end];
            let end = memchr(b'\n', rest).map_or(range.end, |at| start + at);
            let is_last_line = end == range.end;
            if !is_first {
                self.copy(start - 1..start);
            }
            is_first = false;
            self.class_line(start..end, is_last_line, is_last);
            if is_last_line {
                break;
            }
            start = end + 1;
            if start == range.end {
                self.copy(end..start);
            }
        }
    }

    fn class_line(&mut self, line: Range<usize>, is_last_line: bool, is_last: bool) {
        let text = self.slice(&line);
        if is_blank(text) {
            return self.copy(line);
        }
        let words: Vec<_> = super::super::text::words(self.source, line.clone()).collect();
        self.copy(line.start..words[0].start);
        for (index, word) in words.iter().enumerate() {
            if index > 0 {
                self.word(" ");
            }
            self.copy(word.clone());
        }
        let has_space = words.last().is_some_and(|word| word.end < line.end);
        if has_space && is_last_line && !is_last {
            self.word(" ");
        }
    }
}

/// The text before, between and after the expressions in a value.
fn value_texts(
    value: &Range<usize>,
    expressions: &[Range<usize>],
) -> impl Iterator<Item = Range<usize>> {
    let starts = std::iter::once(value.start).chain(expressions.iter().map(|range| range.end));
    let ends = expressions.iter().map(|range| range.start);
    let ranges: Vec<_> = starts
        .zip(ends.chain(std::iter::once(value.end)))
        .map(|(start, end)| start..end)
        .collect();
    ranges.into_iter()
}
