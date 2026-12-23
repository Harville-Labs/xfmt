//! Finds the class that somebody meant to write.

use std::sync::PoisonError;

use super::{
    table::TAILWIND,
    vocabulary::{Parts, Vocabulary},
};

/// A class that exists, and how far it is from what was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Guess {
    pub(super) class: String,
    distance: usize,
    /// Whether a single wrong, missing, extra or swapped letter explains the difference.
    pub(super) is_slip: bool,
}

const LONG: usize = 6;
const SHORTEST: usize = 4;
const SHORTEST_ALONE: usize = 5;
const UNITS: &[&str] = &[
    "px", "rem", "em", "%", "vh", "vw", "dvh", "svh", "lvh", "ch", "ms", "s", "deg", "fr",
];

/// Keeps the nearest of the names that it is shown.
struct Search<'a> {
    written: &'a str,
    /// How many letters may be different.
    most: usize,
    best: Option<(usize, bool, String)>,
}

impl<'a> Search<'a> {
    fn new(written: &'a str) -> Self {
        Self {
            written,
            most: if written.len() < LONG { 1 } else { 2 },
            best: None,
        }
    }

    fn offer(&mut self, name: &str) {
        let most = self.most;
        if name.ends_with('*') || name.len().abs_diff(self.written.len()) > most {
            return;
        }
        let distance = distance(self.written, name);
        if distance == 0 || distance > most {
            return;
        }
        let starts_differently = name.bytes().next() != self.written.bytes().next();
        let found = (distance, starts_differently, name.to_owned());
        if self.best.as_ref().is_none_or(|best| found < *best) {
            self.best = Some(found);
        }
    }

    fn guess(self) -> Option<Guess> {
        let (distance, _, class) = self.best?;
        let digits = |text: &str| -> String { text.matches(char::is_numeric).collect() };
        let is_slip = distance == 1
            && self.written.len() >= SHORTEST
            && digits(&class) == digits(self.written);
        Some(Guess {
            class,
            distance,
            is_slip,
        })
    }
}

impl Vocabulary {
    /// Finds the class that is meant by one that doesn't exist.
    pub(super) fn suggest(&self, class: &str) -> Option<Guess> {
        let known = || self.guesses.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(guess) = known().get(class) {
            return guess.clone();
        }
        let guess = self.search(class);
        known().insert(class.to_owned(), guess.clone());
        guess
    }

    fn search(&self, class: &str) -> Option<Guess> {
        let parts = Parts::of(class);
        let mut variants = String::new();
        let mut wrong: Option<Guess> = None;
        for variant in parts.each_variant() {
            if self.knows_variant(variant) || self.prefix.as_deref() == Some(variant) {
                variants.push_str(variant);
            } else if wrong.is_some() {
                return None;
            } else {
                let mut guess = self.suggest_variant(variant)?;
                guess.is_slip &= !self.is_open || variant.len() >= SHORTEST_ALONE;
                variants.push_str(&guess.class);
                wrong = Some(guess);
            }
            variants.push(':');
        }
        let base = parts.base;
        let (guess, base) = match (wrong, self.knows_base(base)) {
            (Some(guess), true) => (guess, base.to_owned()),
            (None, false) => {
                let guess = self.suggest_base(base)?;
                let base = guess.class.clone();
                (guess, base)
            }
            _ => return None,
        };
        let is_important = class.ends_with('!') || class[parts.variants.len()..].starts_with('!');
        let mark = if is_important { "!" } else { "" };
        Some(Guess {
            class: format!("{variants}{base}{mark}"),
            ..guess
        })
    }

    fn suggest_variant(&self, variant: &str) -> Option<Guess> {
        let compound = TAILWIND.variants("compound").iter();
        let mut inner = compound.filter_map(|start| {
            let rest = variant.strip_prefix(start)?.strip_prefix('-')?;
            let guess = self.suggest_variant(rest)?;
            let class = format!("{start}-{}", guess.class);
            Some(Guess { class, ..guess })
        });
        if let Some(guess) = inner.next() {
            return Some(guess);
        }
        let mut search = Search::new(variant);
        let own = self.variants.iter().map(String::as_str);
        let plain = TAILWIND.variants("plain").iter().copied();
        for name in plain.chain(own).chain(self.theme_names("breakpoint")) {
            search.offer(name);
        }
        search.guess()
    }

    fn suggest_base(&self, base: &str) -> Option<Guess> {
        let slash = base.rfind('/').filter(|_| !base.contains(['[', '(']));
        let (name, modifier) = base.split_at(slash.unwrap_or(base.len()));
        let with_modifier = |guess: Guess| Guess {
            class: guess.class + modifier,
            ..guess
        };
        if let Some(guess) = self.with_brackets(name) {
            return Some(with_modifier(guess));
        }
        let mut search = Search::new(name);
        for table in &self.tables {
            table.plain.keys().for_each(|name| search.offer(name));
        }
        for (root, known) in self.tables.iter().flat_map(|table| &table.roots) {
            for (dash, _) in name.match_indices('-').filter(|(dash, _)| *dash > 0) {
                let (start, value) = (&name[..dash], &name[dash + 1..]);
                if start.len().abs_diff(root.len()) > 2 {
                    continue;
                }
                if start == *root {
                    let themed = known.namespaces.iter();
                    let themed = themed.flat_map(|namespace| self.theme_names(namespace));
                    let values = known.values.iter().copied().chain(themed);
                    let is_name = |value: &&str| !value.contains("--");
                    for value in values.filter(is_name) {
                        search.offer(&format!("{root}-{value}"));
                    }
                } else if !value.is_empty() && self.accepts(known, value) {
                    search.offer(&format!("{root}-{value}"));
                }
            }
        }
        search.most = 1;
        self.own.keys().for_each(|name| search.offer(name));
        let guess = search.guess()?;
        let is_slip = guess.is_slip && (!self.is_open || self.is_sure(name, &guess.class));
        Some(with_modifier(Guess { is_slip, ..guess }))
    }

    /// Whether a name is a mistake even if something that can't be read adds classes and colors.
    fn is_sure(&self, name: &str, guess: &str) -> bool {
        let is_like = |name: &str, guess: &str, least: usize| {
            name.len() >= least && name.bytes().next() == guess.bytes().next()
        };
        let takes_theme = |start: &str| {
            let mut tables = self.tables.iter();
            tables.any(|table| {
                let root = table.roots.get(start);
                root.is_some_and(|root| !root.namespaces.is_empty())
            })
        };
        let dashes = name.match_indices('-').filter(|(dash, _)| *dash > 0);
        let mut themed = dashes.filter(|(dash, _)| takes_theme(&name[..*dash]));
        is_like(name, guess, SHORTEST_ALONE)
            && themed.all(|(dash, _)| {
                let value = guess.strip_prefix(&name[..=dash]);
                value.is_some_and(|value| is_like(&name[dash + 1..], value, LONG))
            })
    }

    /// Whether a value such as `13px` or `#fff` only lacks its brackets.
    fn with_brackets(&self, name: &str) -> Option<Guess> {
        let is_length = |value: &str| {
            let unit =
                value.trim_start_matches(|letter: char| letter.is_ascii_digit() || letter == '.');
            value.starts_with(|first: char| first.is_ascii_digit()) && UNITS.contains(&unit)
        };
        let mut dashes = name.match_indices('-').filter(|(dash, _)| *dash > 0);
        dashes.find_map(|(dash, _)| {
            let (start, value) = (&name[..dash], &name[dash + 1..]);
            let mut tables = self.tables.iter();
            let root = tables.find_map(|table| table.roots.get(start))?;
            let lacks_brackets = value.starts_with('#') || is_length(value);
            (lacks_brackets && root.takes_arbitrary()).then(|| Guess {
                class: format!("{start}-[{value}]"),
                distance: 1,
                is_slip: true,
            })
        })
    }
}

/// How many letters have to be added, removed, changed or swapped with the next one.
fn distance(left: &str, right: &str) -> usize {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=right.len()).collect();
    for (row, letter) in left.iter().enumerate() {
        let mut line = vec![row + 1];
        for (column, other) in right.iter().enumerate() {
            let changed = last[column] + usize::from(letter != other);
            let mut least = changed.min(last[column + 1] + 1).min(line[column] + 1);
            let is_swapped =
                row > 0 && column > 0 && *letter == right[column - 1] && left[row - 1] == *other;
            if is_swapped {
                least = least.min(before[column - 1] + 1);
            }
            line.push(least);
        }
        before = std::mem::replace(&mut last, line);
    }
    last[right.len()]
}
