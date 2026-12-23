//! What Tailwind itself knows. `scripts/tailwind_classes.mjs` writes the table.

use std::{collections::HashMap, sync::LazyLock};

pub(super) static TAILWIND: LazyLock<Table> = LazyLock::new(|| Table::read("tailwindcss"));
pub(super) static ANIMATIONS: LazyLock<Table> = LazyLock::new(|| Table::read("tw-animate-css"));

const TEXT: &str = include_str!("tailwind.txt");

/// The classes that one package brings.
#[derive(Debug, Default)]
pub(super) struct Table {
    /// Classes without a value of their own, and the properties that they set.
    pub(super) plain: HashMap<&'static str, &'static str>,
    pub(super) roots: HashMap<&'static str, Root>,
    /// The names of its theme variables, without the `--`.
    pub(super) theme: Vec<&'static str>,
    variants: HashMap<&'static str, Vec<&'static str>>,
}

/// The start of a class, such as `bg` in `bg-red-500`, and what can follow it.
#[derive(Debug)]
pub(super) struct Root {
    flags: &'static str,
    /// The starts of the theme variables that have its values.
    pub(super) namespaces: Vec<&'static str>,
    pub(super) properties: &'static str,
    pub(super) values: Vec<&'static str>,
}

impl Root {
    pub(super) fn takes_modifier(&self) -> bool {
        self.flags.contains('m')
    }

    pub(super) fn takes_arbitrary(&self) -> bool {
        self.flags.contains('a')
    }

    /// Whether a value is a number that the class accepts.
    pub(super) fn takes_number(&self, value: &str) -> bool {
        let digits =
            |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        let is_decimal = |text: &str| {
            text.split_once('.')
                .is_some_and(|(whole, rest)| digits(whole) && digits(rest))
        };
        let is_quarter = |text: &str| {
            let rest = text
                .split_once('.')
                .map(|(_, rest)| rest.trim_end_matches('0'));
            is_decimal(text) && matches!(rest, Some("" | "25" | "5" | "75"))
        };
        self.flags.chars().any(|flag| match flag {
            'i' => digits(value),
            'q' => digits(value) || is_quarter(value),
            'd' => is_decimal(value),
            'p' => value
                .strip_suffix('%')
                .is_some_and(|value| digits(value) || is_decimal(value)),
            'f' => value.split_once('/').is_some_and(|(top, bottom)| {
                (digits(top) || is_decimal(top)) && (digits(bottom) || is_decimal(bottom))
            }),
            _ => false,
        })
    }
}

impl Table {
    fn read(package: &str) -> Self {
        let mut table = Self::default();
        let mut is_wanted = false;
        for line in TEXT.lines() {
            let mut fields = line.split('\t');
            let mut field = || fields.next().unwrap_or_default();
            let words = |text: &'static str| text.split_ascii_whitespace();
            let kind = field();
            if kind == "package" {
                is_wanted = field() == package;
            } else if is_wanted {
                match kind {
                    "theme" => table.theme = words(field()).collect(),
                    "variant" => {
                        table.variants.insert(field(), words(field()).collect());
                    }
                    "plain" => {
                        let properties = field();
                        let names = words(field()).map(|name| (name, properties));
                        table.plain.extend(names);
                    }
                    _ => {
                        let name = field();
                        let root = Root {
                            flags: field(),
                            namespaces: names(field()),
                            properties: field(),
                            values: words(field()).collect(),
                        };
                        table.roots.insert(name, root);
                    }
                }
            }
        }
        table
    }

    /// The variants of one kind: `plain` ones, `compound` ones that go before another variant, and
    /// those that take `any` word or a `number`.
    pub(super) fn variants(&self, kind: &str) -> &[&'static str] {
        self.variants.get(kind).map_or(&[], Vec::as_slice)
    }
}

fn names(list: &'static str) -> Vec<&'static str> {
    list.split(',').filter(|name| !name.is_empty()).collect()
}
