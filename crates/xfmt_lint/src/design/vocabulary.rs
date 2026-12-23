//! Decides whether Tailwind makes CSS for a class.

use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
};

use super::{
    look::Look,
    sheet::{FindFile, Reader},
    suggest::Guess,
    table::{Root, TAILWIND, Table},
};

/// Classes that only mark an element for the classes of others.
const MARKERS: &[&str] = &["group", "peer", "dark", "light"];

/// The classes that a project can use: those of Tailwind, and what its style sheets add.
#[derive(Debug, Default)]
pub struct Vocabulary {
    pub(super) tables: Vec<&'static Table>,
    theme: HashSet<String>,
    /// The classes of the project, and what they change.
    pub(super) own: HashMap<String, Option<Look>>,
    pub(super) variants: Vec<String>,
    pub(super) safelist: Vec<String>,
    pub(super) prefix: Option<String>,
    /// What was found for the unknown classes so far, as a plugin's class can be there often.
    pub(super) guesses: Mutex<HashMap<String, Option<Guess>>>,
    /// Whether something that can't be read may add to it.
    pub is_open: bool,
}

/// The parts of a class such as `hover:bg-red-500/50!`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Parts<'a> {
    /// Everything up to the last `:`.
    pub(super) variants: &'a str,
    /// What is left, without `!`.
    pub(super) base: &'a str,
}

impl<'a> Parts<'a> {
    pub(super) fn of(class: &'a str) -> Self {
        let at = last_outside_brackets(class, b':').map_or(0, |colon| colon + 1);
        let (variants, base) = class.split_at(at);
        let base = base.strip_suffix('!').unwrap_or(base);
        Self {
            variants,
            base: base.strip_prefix('!').unwrap_or(base),
        }
    }

    pub(super) fn each_variant(&self) -> impl Iterator<Item = &'a str> {
        let mut rest = self.variants;
        std::iter::from_fn(move || {
            let end = positions(rest, b':').next()?;
            let variant = &rest[..end];
            rest = &rest[end + 1..];
            Some(variant)
        })
    }
}

impl Vocabulary {
    /// Reads a style sheet and everything that it imports.
    pub fn read(path: &str, find: FindFile) -> Self {
        let mut vocabulary = Self {
            tables: vec![&TAILWIND],
            ..Self::default()
        };
        let mut reader = Reader {
            vocabulary: &mut vocabulary,
            find,
            seen: Vec::new(),
        };
        reader.file(path);
        vocabulary
    }

    /// Adds the classes that the `<style>` of a component declares.
    pub(super) fn declared_in(style: &[u8]) -> HashMap<String, Option<Look>> {
        let mut own = Self::default();
        let mut reader = Reader {
            vocabulary: &mut own,
            find: &|_| None,
            seen: Vec::new(),
        };
        reader.text(style, "");
        own.own
    }

    pub(super) fn add_table(&mut self, table: &'static Table) {
        self.tables.push(table);
        self.add_theme(table);
    }

    pub(super) fn add_theme(&mut self, table: &'static Table) {
        self.theme
            .extend(table.theme.iter().map(|&name| name.to_owned()));
    }

    /// Follows a line of `@theme`. `initial` takes away what was there before.
    pub(super) fn set_theme(&mut self, name: &str, value: &str) {
        match (name.strip_suffix('*'), value) {
            (Some(start), "initial") => self.theme.retain(|name| !name.starts_with(start)),
            (None, "initial") => {
                self.theme.remove(name);
            }
            _ => {
                self.theme.insert(name.replace("\\.", "_"));
            }
        }
    }

    pub(super) fn declare(&mut self, class: &str) {
        self.own.entry(class.to_owned()).or_default();
    }

    pub(super) fn set_look(&mut self, class: &str, look: Look) {
        if let Some(known) = self.own.get_mut(class) {
            known.get_or_insert(look);
        }
    }

    /// The names of the theme variables that start like this, without that start.
    pub(super) fn theme_names<'a>(&'a self, namespace: &'a str) -> impl Iterator<Item = &'a str> {
        let names = self.theme.iter();
        names.filter_map(move |name| name.strip_prefix(namespace)?.strip_prefix('-'))
    }

    /// Whether Tailwind makes CSS for a class, or nobody can tell.
    pub(super) fn knows(&self, class: &str) -> bool {
        if positions(class, 0).next().is_some() || class.contains(['\\', '$', '{', '<', '&']) {
            return true;
        }
        let parts = Parts::of(class);
        let mut variants = parts.each_variant();
        if let Some(prefix) = &self.prefix
            && variants.next() != Some(prefix)
        {
            return true;
        }
        variants.all(|variant| self.knows_variant(variant)) && self.knows_base(parts.base)
    }

    pub(super) fn knows_base(&self, base: &str) -> bool {
        let is_marker = |name| MARKERS.contains(&name);
        let named = base.split_once('/').map(|(name, _)| name);
        base.is_empty()
            || base.starts_with('[')
            || is_marker(base)
            || named.is_some_and(is_marker)
            || self.own_look(base).is_some()
            || self
                .tables
                .iter()
                .any(|table| table.plain.contains_key(base))
            || self.root_of(base).is_some()
    }

    /// Finds a class of the project and what it changes.
    fn own_look(&self, base: &str) -> Option<Option<Look>> {
        let name = base.split_once('/').map_or(base, |(name, _)| name);
        let exact = self.own.get(name).copied();
        exact.or_else(|| {
            let mut dashes = base.match_indices('-');
            dashes.find_map(|(dash, _)| {
                let pattern = format!("{}*", &base[..=dash]);
                self.own.get(&pattern).copied()
            })
        })
    }

    /// Finds the start of a class if Tailwind accepts what follows it.
    fn root_of<'b>(&self, base: &'b str) -> Option<(&'static Root, &'b str)> {
        let slash = last_outside_brackets(base, b'/');
        let whole = slash.map_or(base, |slash| &base[..slash]);
        let mut roots = self.tables.iter().flat_map(|table| &table.roots);
        let (name, root) = roots.find(|(name, root)| {
            let Some(value) = base.strip_prefix(**name) else {
                return false;
            };
            let is_plain = slash.is_some() && whole == **name && root.takes_modifier();
            is_plain
                || value.strip_prefix('-').is_some_and(|value| {
                    self.accepts(root, value)
                        || slash.is_some_and(|slash| {
                            let value = base.get(name.len() + 1..slash);
                            root.takes_modifier()
                                && value.is_some_and(|value| self.accepts(root, value))
                        })
                })
        })?;
        Some((root, whole.get(name.len() + 1..).unwrap_or_default()))
    }

    /// What a class changes, where `text-red-500` is about the color and `text-sm` isn't.
    fn look_of_root(&self, root: &Root, value: &str) -> Option<Look> {
        let looks = root.properties.split(',');
        let sets_color = Look::of(looks.clone()) == Some(Look::Color);
        let other = looks
            .filter_map(Look::of_property)
            .find(|look| *look != Look::Color);
        let is_size = |value: &str| value.starts_with(|first: char| first.is_ascii_digit());
        let inner = value.trim_start_matches(['[', '(']);
        let is_color = match value.starts_with(['[', '(']) {
            true => !is_size(inner) && !inner.starts_with(['.', '-']) && !inner.contains("calc("),
            false => {
                root.values.contains(&value) && value != "none"
                    || self.theme.contains(&format!("color-{value}"))
            }
        };
        if sets_color && (is_color || other.is_none()) {
            Some(Look::Color)
        } else {
            other.or_else(|| Look::of(root.properties.split(',')))
        }
    }

    pub(super) fn accepts(&self, root: &Root, value: &str) -> bool {
        if value.starts_with(['[', '(']) {
            return root.takes_arbitrary();
        }
        let is_themed = |namespace: &&str| {
            let name = format!("{namespace}-{}", value.replace('.', "_"));
            self.theme.contains(&name)
        };
        root.takes_number(value)
            || root.values.contains(&value)
            || root.namespaces.iter().any(is_themed)
    }

    /// Whether code that adds to this text makes a class that only Tailwind could know.
    pub(super) fn starts_class(&self, text: &str) -> bool {
        let parts = Parts::of(text);
        let name = parts.base.trim_end_matches(['[', '(', '/']);
        let name = name.strip_suffix('-').unwrap_or(name);
        let has_base = !parts.base.is_empty();
        let is_safe = |line: &String| has_base && line.contains(parts.base);
        let is_own =
            |own: &String| has_base && own.starts_with(parts.base) && !self.has_in_tailwind(own);
        let mut variants = parts.each_variant();
        variants.all(|variant| self.knows_variant(variant))
            && !self.safelist.iter().any(is_safe)
            && !self.own.keys().any(is_own)
            && (self
                .tables
                .iter()
                .any(|table| table.roots.contains_key(name))
                || (parts.base.is_empty() && !parts.variants.is_empty()))
    }

    /// Whether a class is there without the project's own rules for it.
    pub fn has_in_tailwind(&self, class: &str) -> bool {
        let is_plain = |table: &&Table| table.plain.contains_key(class);
        self.tables.iter().any(is_plain) || self.root_of(class).is_some()
    }

    pub(super) fn knows_variant(&self, variant: &str) -> bool {
        if variant.starts_with('[') {
            return true;
        }
        let slash = last_outside_brackets(variant, b'/');
        let name = slash.map_or(variant, |slash| &variant[..slash]);
        let is_own = |own: &String| match own.strip_suffix('*') {
            Some(start) => name.starts_with(start),
            None => own == name,
        };
        if self.variants.iter().any(is_own)
            || TAILWIND.variants("plain").contains(&name)
            || self.theme.contains(&format!("breakpoint-{name}"))
        {
            return true;
        }
        let after = |start: &str| name.strip_prefix(start);
        let is_size = |size: &str, namespace: &str| {
            size.starts_with(['[', '(']) || self.theme.contains(&format!("{namespace}-{size}"))
        };
        let screen = after("min-").or_else(|| after("max-"));
        let container = after("@min-")
            .or_else(|| after("@max-"))
            .or_else(|| after("@"));
        if screen.is_some_and(|size| is_size(size, "breakpoint"))
            || container.is_some_and(|size| is_size(size, "container"))
        {
            return true;
        }
        let rest_of = |kind: &str| {
            let names = TAILWIND.variants(kind).iter();
            let rest = names.filter_map(|start| name.strip_prefix(start)?.strip_prefix('-'));
            rest.max_by_key(|rest| std::cmp::Reverse(rest.len()))
        };
        let is_number = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
        rest_of("any").is_some_and(|rest| !rest.is_empty())
            || rest_of("number").is_some_and(|rest| rest.starts_with(['[', '(']) || is_number(rest))
            || rest_of("compound")
                .is_some_and(|rest| rest.starts_with(['[', '(']) || self.knows_variant(rest))
    }

    /// What a class changes, if the design system decides it.
    pub(super) fn look_of(&self, class: &str) -> Option<Look> {
        let base = Parts::of(class).base;
        if let Some(property) = base.strip_prefix('[') {
            let (property, _) = property.split_once(':')?;
            return Look::of_property(property);
        }
        if let Some(look) = self.own_look(base) {
            return look;
        }
        let mut tables = self.tables.iter();
        if let Some(properties) = tables.find_map(|table| table.plain.get(base)) {
            return Look::of(properties.split(','));
        }
        let (root, value) = self.root_of(base)?;
        self.look_of_root(root, value)
    }
}

/// The places of a byte outside any brackets. With 0, the places where the brackets don't match.
fn positions(text: &str, wanted: u8) -> impl Iterator<Item = usize> {
    let mut depth = 0i32;
    let bytes = text.bytes().chain([0]).enumerate();
    bytes.filter_map(move |(at, byte)| {
        match byte {
            b'[' | b'(' => depth += 1,
            b']' | b')' => depth -= 1,
            _ => {}
        }
        let is_wrong = byte == 0 && depth != 0;
        let is_found = byte != 0 && byte == wanted && depth == 0;
        (is_wrong && wanted == 0 || is_found).then_some(at)
    })
}

fn last_outside_brackets(text: &str, wanted: u8) -> Option<usize> {
    positions(text, wanted).last()
}
