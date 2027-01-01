//! Finds settings of checkers that a branch loosened.

#[cfg(test)]
mod tests;

use std::{collections::BTreeMap, path::Path};

use serde_json::Value;
use xfmt_lint::Spot;

use super::{
    Change, START, Weakening,
    strictness::{Kind, Meaning, Notation, kind},
};
use crate::config::FILE_NAME;

/// What names an entry in a list of tables.
const NAMES: &[&str] = &["name", "rule", "module", "paths"];
const STRICT: &str = "compilerOptions/strict";
/// Settings that a file in a subfolder takes from those around it.
const LIMITS: &str = "limits/";
const EXTENDS: &str = "extends";
/// Settings of Ruff that used to be one level higher.
const RUFF_BEFORE_LINT: &[&str] = &[
    "tool/ruff/ignore",
    "tool/ruff/extend-ignore",
    "tool/ruff/select",
    "tool/ruff/extend-select",
    "tool/ruff/per-file-ignores/*",
    "tool/ruff/mccabe/max-complexity",
];
/// Stands for a slash that is part of a key.
const INNER_SLASH: &str = "\u{1f}";
const MOST_ENTRIES: usize = 3;

/// Settings by their keys, with `/` in between. A list has its entries as text.
type Settings = BTreeMap<String, Setting>;

#[derive(Debug, Clone, PartialEq)]
enum Setting {
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<String>),
}

pub(super) fn knows(path: &Path) -> bool {
    kind(path).is_some()
}

/// Compares the settings in a file. `outer` are the `xfmt.toml` files around it, if it is one too.
pub(super) fn check(change: &Change, outer: &[String]) -> Vec<Weakening> {
    let Some(kind) = kind(&change.path) else {
        return Vec::new();
    };
    let is_own = change.path.ends_with(FILE_NAME);
    let is_inner = is_own && change.path != Path::new(FILE_NAME);
    let nothing = Vec::new();
    let Some(old) = change.old.as_ref().or(is_inner.then_some(&nothing)) else {
        return Vec::new();
    };
    let text = match &change.new {
        Some(new) => String::from_utf8_lossy(new).into_owned(),
        None if is_own => String::new(),
        None => return Vec::new(),
    };
    let read = |text: &str| settings(text, kind.notation);
    let (Some(mut old), Some(mut new)) = (read(&String::from_utf8_lossy(old)), read(&text)) else {
        return Vec::new();
    };
    for (key, limit) in outer.iter().filter_map(|text| read(text)).flatten() {
        if key.starts_with(LIMITS) {
            old.entry(key.clone()).or_insert_with(|| limit.clone());
            new.entry(key).or_insert(limit);
        }
    }
    let versions = Versions {
        kind: &kind,
        old: &old,
        new: &new,
    };
    let keys = old
        .keys()
        .chain(new.keys().filter(|key| !old.contains_key(*key)));
    let found = keys.filter_map(|key| {
        let mut settings = kind.settings.iter();
        let (_, meaning) = settings.find(|(pattern, _)| fits(pattern, key))?;
        let message = versions.compare(key, *meaning)?;
        Some(Weakening::at(spot_of(&text, key), message))
    });
    found.collect()
}

struct Versions<'a> {
    kind: &'a Kind,
    old: &'a Settings,
    new: &'a Settings,
}

impl Versions<'_> {
    fn compare(&self, key: &str, meaning: Meaning) -> Option<String> {
        let shown = key.replace('/', ".").replace(INNER_SLASH, "/");
        let (old, new) = (self.old.get(key), self.new.get(key));
        match meaning {
            Meaning::On(default) => {
                let was_on = self.is_on(self.old, key, default);
                let has_new_base = self.old.get(EXTENDS) != self.new.get(EXTENDS);
                let is_loose = was_on
                    && !self.is_on(self.new, key, default)
                    && !(new.is_none() && has_new_base);
                is_loose.then(|| format!("`{shown}` is no longer on."))
            }
            Meaning::Off => {
                let is_on = |value| value == Some(&Setting::Bool(true));
                (is_on(new) && !is_on(old)).then(|| format!("`{shown}` is on now."))
            }
            Meaning::Exception => {
                let is_new = old.is_none() && new.is_some();
                is_new.then(|| format!("`{shown}` is a new exception."))
            }
            Meaning::Exceptions => compare_lists(&shown, old, new, true),
            Meaning::ExceptionsOfFile => {
                let former = if old.is_none() {
                    self.former_name(key)
                } else {
                    old
                };
                compare_lists(&shown, former, new, true)
            }
            Meaning::Demands => {
                if self.is_whole_gone(key) || (old.is_none() && new.is_some()) {
                    return None;
                }
                compare_lists(&shown, old, new, false)
            }
            Meaning::Fence if old.is_some() && new.is_none() => {
                let message = || format!("`{shown}` is gone.");
                (!self.is_whole_gone(key)).then(message)
            }
            Meaning::Fence => old.and_then(|_| compare_lists(&shown, old, new, true)),
            Meaning::AtMost(default) => {
                let general = key.rsplit_once("/limits/").map(|(_, limit)| limit);
                let general = general.map(|limit| format!("limits/{limit}"));
                let fallback = |settings: &Settings| {
                    let general = general.as_ref().and_then(|key| settings.get(key));
                    general.and_then(number).or(default)
                };
                let before = old.and_then(number).or_else(|| fallback(self.old))?;
                let after = new.and_then(number).or_else(|| fallback(self.new));
                match after {
                    Some(after) if after > before => {
                        Some(format!("`{shown}` went from {before} to {after}."))
                    }
                    None => Some(format!("`{shown}` is gone, which was {before}.")),
                    Some(_) => None,
                }
            }
            Meaning::AtLeast => {
                let (before, after) = (old.and_then(number)?, new.and_then(number));
                let is_loose = after.is_none_or(|after| after < before);
                let after = after.map_or("nothing".to_owned(), |after| after.to_string());
                is_loose.then(|| format!("`{shown}` went from {before} to {after}."))
            }
            Meaning::Levels(levels, missing) => {
                let rank = |value: Option<&Setting>| {
                    let text = match value {
                        None => return Some(missing),
                        Some(Setting::Text(text)) => text.clone(),
                        Some(Setting::Bool(is_on)) => is_on.to_string(),
                        Some(_) => return None,
                    };
                    levels.iter().position(|level| *level == text)
                };
                let (before, after) = (rank(old)?, rank(new)?);
                let is_loose = after < before;
                is_loose.then(|| match new {
                    Some(_) => format!("`{shown}` is only `{}` now.", levels[after]),
                    None => format!("`{shown}` is gone, which was `{}`.", levels[before]),
                })
            }
            Meaning::Name => {
                let name = key.split('/').nth(1)?;
                let others = ["check", "layer"].map(|kind| format!("{kind}/{name}/name"));
                let is_gone = !others.iter().any(|key| self.new.contains_key(key));
                is_gone.then(|| format!("The check `{name}` is gone."))
            }
        }
    }

    /// The exceptions of a file that is gone from the same table, if they cover those of a new one.
    fn former_name(&self, key: &str) -> Option<&Setting> {
        let (table, _) = key.rsplit_once('/')?;
        let new = self.new.get(key);
        let mut gone = self.old.iter().filter(|(other, _)| {
            other
                .rsplit_once('/')
                .is_some_and(|(other, _)| other == table)
                && !self.new.contains_key(*other)
        });
        gone.find_map(|(_, old)| {
            compare_lists("", Some(old), new, true)
                .is_none()
                .then_some(old)
        })
    }

    fn is_on(&self, settings: &Settings, key: &str, default: bool) -> bool {
        let is_strict = || {
            self.kind.strict.contains(&key) && settings.get(STRICT) == Some(&Setting::Bool(true))
        };
        match settings.get(key) {
            Some(Setting::Bool(is_on)) => *is_on,
            _ => default || is_strict(),
        }
    }

    /// Whether the check or layer that a key belongs to was deleted or became the other of the two.
    fn is_whole_gone(&self, key: &str) -> bool {
        let mut parts = key.split('/');
        let (Some(kind), Some(name)) = (parts.next(), parts.next()) else {
            return false;
        };
        let name = format!("{kind}/{name}/name");
        self.old.contains_key(&name) && !self.new.contains_key(&name)
    }
}

/// Finds entries that came or went. An entry with a `!` in front means the opposite.
fn compare_lists(
    key: &str,
    old: Option<&Setting>,
    new: Option<&Setting>,
    are_exceptions: bool,
) -> Option<String> {
    let entries = |value: Option<&Setting>| match value {
        Some(Setting::List(entries)) => entries.clone(),
        Some(Setting::Text(entry)) => vec![entry.clone()],
        _ => Vec::new(),
    };
    let (old, new) = (entries(old), entries(new));
    let is_reversed = |entry: &&String| entry.starts_with('!');
    let missing_in = |list: &[String], entry: &&String| !list.contains(entry);
    let added = new.iter().filter(|entry| missing_in(&old, entry));
    let added: Vec<_> = added
        .filter(|entry| is_reversed(entry) != are_exceptions)
        .collect();
    let removed = old.iter().filter(|entry| missing_in(&new, entry));
    let removed: Vec<_> = removed
        .filter(|entry| is_reversed(entry) == are_exceptions)
        .collect();
    let list = |entries: &[&String]| {
        let shown = entries.iter().take(MOST_ENTRIES);
        let shown: Vec<_> = shown.map(|entry| format!("`{entry}`")).collect();
        let more = entries.len().saturating_sub(MOST_ENTRIES);
        let more = (more > 0).then(|| format!(" and {more} more"));
        shown.join(", ") + &more.unwrap_or_default()
    };
    if !added.is_empty() {
        return Some(format!("`{key}` now has {}.", list(&added)));
    }
    (!removed.is_empty()).then(|| format!("`{key}` no longer has {}.", list(&removed)))
}

fn number(value: &Setting) -> Option<f64> {
    match value {
        Setting::Number(number) => Some(*number),
        _ => None,
    }
}

fn settings(text: &str, notation: Notation) -> Option<Settings> {
    let value = match notation {
        Notation::Json => xfmt_repo::read_json(text)?,
        Notation::Toml => serde_json::to_value(text.parse::<toml::Table>().ok()?).ok()?,
    };
    let mut settings = Settings::new();
    flatten(&value, String::new(), &mut settings);
    let old_ruff: Vec<_> = settings
        .keys()
        .filter(|key| fits_any(RUFF_BEFORE_LINT, key))
        .cloned()
        .collect();
    for key in old_ruff {
        if let Some(setting) = settings.remove(&key) {
            let key = key.replacen("tool/ruff/", "tool/ruff/lint/", 1);
            settings.entry(key).or_insert(setting);
        }
    }
    Some(settings)
}

fn flatten(value: &Value, key: String, settings: &mut Settings) {
    let join = |part: &str| {
        let part = part.trim_matches('/').replace('/', INNER_SLASH);
        if key.is_empty() {
            part
        } else {
            format!("{key}/{part}")
        }
    };
    let setting = match value {
        Value::Object(table) => {
            for (name, value) in table {
                flatten(value, join(name), settings);
            }
            return;
        }
        Value::Array(tables) if tables.iter().any(Value::is_object) => {
            for (index, table) in tables.iter().enumerate() {
                let name = NAMES.iter().find_map(|name| table.get(*name));
                let name = name.map_or_else(|| index.to_string(), text_of);
                flatten(table, join(&name), settings);
            }
            return;
        }
        Value::Array(entries) => {
            let entries = entries.iter().map(text_of);
            match settings.get_mut(&key) {
                Some(Setting::List(known)) => {
                    known.extend(entries);
                    return;
                }
                _ => Setting::List(entries.collect()),
            }
        }
        Value::Bool(is_on) => Setting::Bool(*is_on),
        Value::Number(number) => Setting::Number(number.as_f64().unwrap_or_default()),
        Value::String(text) => Setting::Text(text.clone()),
        Value::Null => return,
    };
    let key = key
        .strip_suffix("/level")
        .map_or(key.clone(), str::to_owned);
    settings.insert(key, setting);
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(entries) => entries.iter().map(text_of).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

fn fits_any(patterns: &[&str], key: &str) -> bool {
    patterns.iter().any(|pattern| fits(pattern, key))
}

/// Whether a pattern such as `check/*/name` stands for a key.
fn fits(pattern: &str, key: &str) -> bool {
    let mut parts = key.split('/');
    let all = pattern.split('/').all(|wanted| {
        let Some(part) = parts.next() else {
            return false;
        };
        match wanted.split_once('*') {
            Some((start, end)) => part.starts_with(start) && part.ends_with(end),
            None => part == wanted,
        }
    });
    all && parts.next().is_none()
}

/// Where the file sets a key, or its start if the key is gone. A name in front of the key tells
/// tables of the same kind apart.
fn spot_of(text: &str, key: &str) -> Spot {
    let mut from = 0;
    let mut line = None;
    for part in key.split('/') {
        let part = part.replace(INNER_SLASH, "/");
        let part = part.split(", ").next().unwrap_or_default();
        if let Some(at) = text.get(from..).and_then(|rest| rest.find(part)) {
            from += at;
            line = Some(from);
        }
    }
    let last = key.rsplit('/').next().unwrap_or_default();
    let last = last.replace(INNER_SLASH, "/");
    line.filter(|&at| text[at..].starts_with(&last))
        .map_or(START, |at| {
            let before = &text[..at];
            let start = before.rfind('\n').map_or(0, |newline| newline + 1);
            let count = |count| u32::try_from(count).unwrap_or(u32::MAX);
            Spot {
                line: count(before.matches('\n').count() + 1),
                column: count(before[start..].chars().count() + 1),
            }
        })
}
