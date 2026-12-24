use std::ops::Range;

use memchr::memchr;
use xfmt_syntax::Attribute;

use super::{
    super::{
        head::find_word,
        layout::Layout,
        text::{is_blank, trimmed, words},
    },
    Page,
};
use crate::{
    Style, css,
    typescript::{Form, Group, Id, Kind, Manner, When},
};

/// What the value of an attribute is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Text,
    Classes,
    Style,
    Loop,
    Handler,
    /// Some code of one form.
    Code(Form),
}

impl Role {
    pub(super) fn of(name: &[u8], value: &[u8], element: &[u8], is_root: bool) -> Self {
        let has_code = memchr::memmem::find(value, b"{{").is_some();
        let is_slot =
            |name: &[u8]| matches!(name, b"slot-scope" | b"v-slot") || name.starts_with(b"v-slot:");
        match name {
            _ if is_blank(value) => Self::Text,
            b"class" if !has_code => Self::Classes,
            b"style" if !has_code => Self::Style,
            b"v-for" => Self::Loop,
            b"generic" if is_root && element == b"script" => Self::Code(Form::TypeParameters),
            [b'#', ..] => Self::Code(Form::Parameters),
            name if is_slot(name) => Self::Code(Form::Parameters),
            [b'@', ..] => Self::Handler,
            name if name.starts_with(b"v-on:") => Self::Handler,
            [b':' | b'.', ..] => Self::Code(Form::Action),
            name if name.starts_with(b"v-") => Self::Code(Form::Action),
            _ => Self::Text,
        }
    }
}

/// The parts of `(a, b) in c`.
pub(super) struct Loop {
    pub(super) names: Range<usize>,
    pub(super) word: Range<usize>,
    pub(super) list: Range<usize>,
}

impl Loop {
    pub(super) fn read(source: &[u8], value: Range<usize>) -> Option<Self> {
        let words = [&b"in"[..], b"of"].into_iter();
        let word = words
            .filter_map(|word| find_word(source, value.clone(), word))
            .min_by_key(|word| word.start)?;
        let mut names = trimmed(source, value.start..word.start);
        let list = trimmed(source, word.end..value.end);
        let text = &source[names.clone()];
        if text.starts_with(b"(") && text.ends_with(b")") {
            names = trimmed(source, names.start + 1..names.end - 1);
        }
        (!names.is_empty() && !list.is_empty()).then_some(Self { names, word, list })
    }
}

/// Whether a value has parts that HTML reads in another way, or that would need that.
pub(super) fn is_escaped(value: &[u8]) -> bool {
    let has_entity = value
        .windows(2)
        .any(|pair| pair[0] == b'&' && (pair[1].is_ascii_alphanumeric() || pair[1] == b'#'));
    let has_quote = memchr(b'"', value).is_some()
        && value.iter().any(|byte| matches!(byte, b'`' | b'/' | b'\\'));
    has_entity || has_quote || memchr::memmem::find(value, b"\\'").is_some()
}

impl Page<'_, '_> {
    /// Writes the opening tag. Returns its group, which decides about the lines of the content.
    pub(in super::super) fn opening_tag(&mut self, id: u32) -> Id {
        let group = self.doc.open(Group::Fits);
        self.opening_start(id);
        self.attributes(id);
        if !self.is_self_closing(id) {
            self.opening_end(id);
        }
        self.doc.close();
        group
    }

    fn attributes(&mut self, id: u32) {
        let attributes = self.attributes_of(id);
        let is_closed = self.is_self_closing(id);
        let element = self.name_of(id);
        let is_root = self.node(id).parent == 0;
        if attributes.is_empty() {
            if is_closed {
                self.word(" ");
            }
            return;
        }
        let is_lone_source = element == b"script"
            && matches!(&*attributes, [only] if self.slice(&only.name) == b"src")
            && self.node(id).inner.is_empty();
        if is_lone_source {
            self.word(" ");
            self.vue_attribute(&attributes[0], element, is_root);
            if is_closed {
                self.word(" ");
            }
            return;
        }
        self.indented(|layout| {
            for attribute in &attributes {
                layout.line();
                layout.vue_attribute(attribute, element, is_root);
            }
        });
        let has_end = self
            .first(id)
            .is_some_and(|first| self.takes_end_of_opening_tag(first))
            || is_closed && self.gives_end_away(id) && self.fact(id).next.is_none();
        if !has_end {
            self.doc.line(is_closed, When::ALWAYS);
        } else if is_closed {
            self.word(" ");
        }
    }
}

impl Layout<'_> {
    fn vue_attribute(&mut self, attribute: &Attribute, element: &[u8], is_root: bool) {
        let range = attribute.start..attribute.end;
        let Some(value) = attribute.value.clone() else {
            return self.copy(range);
        };
        let name = self.slice(&attribute.name);
        let text = self.slice(&value);
        let role = Role::of(name, text, element, is_root);
        let has_quote = memchr(b'"', text).is_some();
        if role == Role::Text && has_quote || role != Role::Text && is_escaped(text) {
            return self.copy(range);
        }
        self.copy(attribute.name.clone());
        self.word("=\"");
        let mark = self.doc.mark();
        self.doc.open(Group::Fits);
        let is_written = match role {
            Role::Text => false,
            Role::Classes => {
                for (index, word) in words(self.source, value.clone()).enumerate() {
                    if index > 0 {
                        self.word(" ");
                    }
                    self.copy(word);
                }
                true
            }
            Role::Style => self.declarations(value.clone()),
            Role::Loop => self.loop_head(value.clone()),
            Role::Handler => {
                self.value_code(value.clone(), Form::Action)
                    || self.value_code(value.clone(), Form::Statements)
            }
            Role::Code(form) => self.value_code(value.clone(), form),
        };
        if is_written {
            self.doc.close();
        } else {
            self.doc.reset(mark);
            self.copy(value);
        }
        self.word("\"");
    }

    fn quoted_code(&mut self, code: Range<usize>, form: Form) -> bool {
        let manner = Manner {
            form,
            quote: b'\'',
            is_flat: false,
        };
        self.known_code(code, manner).is_some()
    }

    fn value_code(&mut self, value: Range<usize>, form: Form) -> bool {
        let code = trimmed(self.source, value);
        let may_hug = match form {
            Form::Parameters | Form::TypeParameters => memchr(b',', self.slice(&code)).is_none(),
            _ => matches!(self.source[code.start], b'{' | b'[' | b'\'' | b'"' | b'`'),
        };
        let hugs = match form {
            Form::Parameters => true,
            Form::Action if may_hug => matches!(
                self.fragments.kind(self.source, code.clone(), form),
                Some(Kind::Object | Kind::Array | Kind::String | Kind::Template)
            ),
            _ => may_hug,
        };
        if hugs {
            return self.quoted_code(code, form);
        }
        let mark = self.doc.mark();
        self.doc.indent(When::ALWAYS);
        self.soft_line();
        let is_written = self.quoted_code(code, form);
        self.doc.dedent(When::ALWAYS);
        self.soft_line();
        if !is_written {
            self.doc.reset(mark);
        }
        is_written
    }

    fn loop_head(&mut self, value: Range<usize>) -> bool {
        let Some(head) = Loop::read(self.source, value) else {
            return false;
        };
        let Some(count) = self
            .fragments
            .count(self.source, head.names.clone(), Form::Parameters)
        else {
            return false;
        };
        let mut is_written = true;
        self.group(Group::Fits, |layout| {
            if count == 1 {
                is_written = layout.quoted_code(head.names, Form::Parameters);
                return;
            }
            layout.word("(");
            layout.indented(|layout| {
                layout.soft_line();
                layout.group(Group::Fits, |layout| {
                    is_written = layout.quoted_code(head.names, Form::Parameters);
                });
            });
            layout.soft_line();
            layout.word(")");
        });
        self.word(" ");
        self.copy(head.word);
        self.word(" ");
        self.group(Group::Fits, |layout| {
            is_written &= layout.quoted_code(head.list, Form::Action);
        });
        is_written
    }

    fn declarations(&mut self, value: Range<usize>) -> bool {
        let Some(declarations) = declarations(self.sheet, self.slice(&value), self.style) else {
            return false;
        };
        self.indented(|layout| {
            for (index, declaration) in declarations.iter().enumerate() {
                if index == 0 {
                    layout.soft_line();
                } else {
                    layout.word(";");
                    layout.line();
                }
                layout.doc.scratch(|out| out.extend_from_slice(declaration));
            }
        });
        self.doc.word_when(";", When::BROKEN);
        self.soft_line();
        true
    }
}

/// The declarations in a `style` attribute as the formatter for CSS writes them, unless one
/// doesn't fit on a line or holds what the attribute can't.
pub(super) fn declarations(
    sheet: &mut css::Document,
    value: &[u8],
    style: Style,
) -> Option<Vec<Vec<u8>>> {
    if value.iter().any(|byte| matches!(byte, b'{' | b'}' | b'/')) {
        return None;
    }
    let mut out = Vec::new();
    let rule = [b"a{", value, b"}"].concat();
    sheet.format(&rule, style, &mut out).ok()?;
    let body = out.strip_prefix(b"a {\n")?.strip_suffix(b"}\n")?;
    let lines = body.split_inclusive(|&byte| byte == b'\n');
    let declarations = lines.map(|line| {
        let line = line.strip_suffix(b";\n")?.trim_ascii_start();
        let is_whole = memchr(b':', line).is_some() && memchr(b'"', line).is_none();
        is_whole.then(|| line.to_vec())
    });
    declarations.collect()
}
