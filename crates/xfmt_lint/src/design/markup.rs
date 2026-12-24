//! Finds the elements of a file and the classes that they get.

use std::{collections::HashMap, ops::Range};

use xfmt_syntax::{ClassAttribute, ComponentReader, Framework, Grammar, Syntax, script};

use crate::code::word;

use super::pieces::{Lexer, Piece, close_of, top_level};

/// The classes of one element.
#[derive(Debug, Clone)]
pub(super) struct Site<'a> {
    pub(super) element: &'a str,
    pub(super) attribute: &'a str,
    pub(super) value: Value,
}

#[derive(Debug, Clone)]
pub(super) enum Value {
    /// A class of its own, as in `class:active`.
    Name(Range<usize>),
    Text(Range<usize>),
    /// Text with `{code}` in it.
    Mixed(Range<usize>),
    Expression(Range<usize>),
    Code(Vec<Piece>),
}

/// The parts of a file that can hold classes.
#[derive(Default)]
pub(super) struct Parts<'a> {
    pub(super) sites: Vec<Site<'a>>,
    pub(super) scripts: Vec<Vec<Piece>>,
    pub(super) styles: Vec<Range<usize>>,
}

impl<'a> Parts<'a> {
    pub(super) fn read(
        syntax: &'static Syntax,
        source: &'a str,
        lexer: &mut Lexer,
    ) -> Option<Self> {
        let bytes = source.as_bytes();
        let Grammar::Component(framework) = syntax.grammar else {
            let code = lexer.file(syntax, bytes, 0..bytes.len());
            let sites = if syntax.grammar.has_jsx() {
                jsx_sites(source, &code)
            } else {
                Vec::new()
            };
            return Some(Self {
                sites,
                scripts: vec![code],
                styles: Vec::new(),
            });
        };
        let reader = ComponentReader::new(framework);
        let component = reader.read_with_classes(bytes).ok()?;
        let scripts = component.scripts.iter();
        let scripts = scripts.map(|embedded| {
            let syntax = script(embedded.dialect);
            lexer.file(syntax, bytes, embedded.start..embedded.end)
        });
        let sites = component.classes.iter();
        Some(Self {
            scripts: scripts.collect(),
            sites: sites
                .map(|found| markup_site(framework, source, found))
                .collect(),
            styles: component.styles,
        })
    }
}

fn markup_site<'a>(framework: Framework, source: &'a str, found: &ClassAttribute) -> Site<'a> {
    let attribute = &source[found.name.clone()];
    let bound = attribute
        .strip_prefix("v-bind:")
        .or_else(|| attribute.strip_prefix(':'));
    let (attribute, value) = if let Some(name) = attribute.strip_prefix("class:") {
        let start = found.name.end - name.len();
        ("class", Value::Name(start..found.name.end))
    } else if framework == Framework::Svelte {
        (attribute, Value::Mixed(found.value.clone()))
    } else if let Some(name) = bound {
        (name, Value::Expression(found.value.clone()))
    } else {
        (attribute, Value::Text(found.value.clone()))
    };
    Site {
        element: &source[found.element.clone()],
        attribute,
        value,
    }
}

/// A tag of JSX that isn't closed yet.
struct Tag<'a> {
    element: &'a str,
    depth: usize,
}

pub(super) fn jsx_sites<'a>(source: &'a str, code: &[Piece]) -> Vec<Site<'a>> {
    let mut sites = Vec::new();
    let mut tags: Vec<Tag> = Vec::new();
    let mut depth = 0usize;
    for (at, piece) in code.iter().enumerate() {
        let next = code.get(at + 1);
        if piece.code.is(b'<') {
            let is_operand = at > 0 && ends_operand(source, &code[at - 1]);
            if let Some(name) = next
                && name.code.is_word()
                && name.start == piece.end
                && !is_operand
            {
                let element = element_name(source, name.start);
                tags.push(Tag { element, depth });
            }
        } else if piece.code.is(b'>') {
            if tags.last().is_some_and(|tag| tag.depth == depth) {
                tags.pop();
            }
        } else if piece.code.opens() {
            depth += 1;
        } else if piece.code.closes() {
            depth = depth.saturating_sub(1);
        } else if let Some(tag) = tags.last()
            && tag.depth == depth
            && piece.code.is_word()
            && next.is_some_and(|next| next.code.is(b'='))
        {
            let attribute = &source[piece.start..piece.end];
            let value = holds_classes(attribute).then(|| jsx_value(source, code, at + 2));
            sites.extend(value.flatten().map(|value| Site {
                element: tag.element,
                attribute,
                value,
            }));
        }
    }
    sites
}

fn holds_classes(attribute: &str) -> bool {
    let name = attribute.to_ascii_lowercase();
    ["class", "classes", "classname", "classnames"]
        .iter()
        .any(|ending| name.ends_with(ending))
}

fn jsx_value(source: &str, code: &[Piece], at: usize) -> Option<Value> {
    let first = code.get(at)?;
    if first.code.is_string() && !source[first.start..].starts_with('`') {
        return Some(Value::Text(first.start + 1..first.end.saturating_sub(1)));
    }
    let close = close_of(code, at).filter(|_| first.code.is(b'{'))?;
    Some(Value::Code(code[at + 1..close].to_vec()))
}

fn ends_operand(source: &str, piece: &Piece) -> bool {
    let is_keyword = matches!(
        &source[piece.start..piece.end],
        "return" | "default" | "case"
    );
    let is_name = piece.code.is_word() && !is_keyword;
    is_name || piece.code.is(b')') || piece.code.is(b']') || piece.code == crate::code::Code::NUMBER
}

fn element_name(source: &str, start: usize) -> &str {
    let is_part =
        |letter: char| letter.is_alphanumeric() || matches!(letter, '.' | '_' | '$' | '-');
    let rest = &source[start..];
    let end = rest.find(|letter| !is_part(letter));
    &rest[..end.unwrap_or(rest.len())]
}

/// A name that a script imports.
#[derive(Debug, Clone, Copy)]
pub(super) struct Import<'a> {
    pub(super) local: &'a str,
    /// What the module calls it, or `*` for everything in it.
    name: &'a str,
    pub(super) from: &'a str,
}

impl<'a> Import<'a> {
    /// Whether an element is this, or a part of it. Vue allows `my-button` for `MyButton`.
    pub(super) fn is_for(&self, element: &str) -> bool {
        let name = element.split('.').next().unwrap_or(element);
        let plain = |text: &str| text.replace('-', "").to_lowercase();
        self.local == name || (name.contains('-') && plain(self.local) == plain(name))
    }

    /// What the module calls an element.
    pub(super) fn name_in(&self, element: &'a str) -> &'a str {
        let part = element.split('.').nth(1).filter(|_| self.name == "*");
        part.unwrap_or(self.name)
    }
}

/// Finds the names that a script imports, and what from.
pub(super) fn imports<'a>(source: &'a str, code: &[Piece]) -> Vec<Import<'a>> {
    let text = |piece: &Piece| &source[piece.start..piece.end];
    let mut found = Vec::new();
    for at in 0..code.len() {
        if code[at].code != word::IMPORT || !code[at].starts_line {
            continue;
        }
        let from = code[at..]
            .iter()
            .position(|piece| piece.code == word::FROM)
            .map(|from| at + from)
            .and_then(|from| Some((from, code.get(from + 1)?)));
        let Some((end, module)) = from.filter(|(_, module)| module.code.is_string()) else {
            continue;
        };
        let from = text(module).trim_matches(['"', '\'']);
        let mut is_listed = false;
        for piece in at + 1..end {
            is_listed |= code[piece].code.is(b'{');
            let ends_name = code[piece + 1].code.is_any(b",}") || piece + 1 == end;
            if !code[piece].code.is_word() || !ends_name {
                continue;
            }
            let local = text(&code[piece]);
            let is_renamed = text(&code[piece - 1]) == "as";
            let name = match (is_listed, is_renamed) {
                (true, true) => text(&code[piece - 2]),
                (true, false) => local,
                (false, true) => "*",
                (false, false) => "default",
            };
            found.push(Import { local, name, from });
        }
    }
    found
}

/// Finds the constants of a script and their values. A name that is there twice is left out.
pub(super) fn constants<'a>(source: &'a [u8], code: &[Piece]) -> HashMap<&'a [u8], Vec<Piece>> {
    let mut found: HashMap<&[u8], Option<Vec<Piece>>> = HashMap::new();
    for at in 0..code.len() {
        if !matches!(code[at].code, word::CONST | word::LET) {
            continue;
        }
        let Some(name) = code.get(at + 1).filter(|name| name.code.is_word()) else {
            continue;
        };
        let value = constant_value(&code[at + 2..]).map(<[Piece]>::to_vec);
        let value = value.filter(|_| code[at].code == word::CONST);
        let name = &source[name.start..name.end];
        found
            .entry(name)
            .and_modify(|known| *known = None)
            .or_insert(value);
    }
    let found = found.into_iter();
    found
        .filter_map(|(name, value)| Some((name, value?)))
        .collect()
}

/// The value after the name of a constant and its type.
fn constant_value(code: &[Piece]) -> Option<&[Piece]> {
    let equals = top_level(code, |at| code[at].code.is(b'=') || code[at].code.is(b';'))?;
    let value = &code[equals + 1..];
    let starts_statement = |at: usize| {
        let is_joined = |piece: &Piece| {
            !piece.code.is_word() && !piece.code.is_string() && !piece.code.closes()
        };
        at > 0 && value[at].starts_line && value[at].code.is_word() && !is_joined(&value[at - 1])
    };
    let end = top_level(value, |at| {
        value[at].code.is_any(b";,)}]") || starts_statement(at)
    });
    code[equals]
        .code
        .is(b'=')
        .then(|| &value[..end.unwrap_or(value.len())])
}
