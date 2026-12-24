//! Decides whether a parameter is wrong, or what the calls pass to it.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    Cause, Origin, SMALLEST, Sources,
    clues::{self, Clue, Language, Subject},
    source,
};
use crate::places::Place;

/// What a type has in it if there may be no value.
const NOTHING: [&str; 4] = ["none", "null", "undefined", "option"];

/// Whether the parameter is what is wrong, and not where the arguments come from. Arguments that
/// share a name or mostly come from one function can share a mistake, and one that is only
/// sometimes missing fits the parameter otherwise. A literal says for itself what the caller means.
pub(super) fn is_against<'a>(
    errors: impl Iterator<Item = &'a Place>,
    cause: &Cause,
    sources: &mut Sources,
) -> bool {
    let mut arguments: BTreeSet<(String, usize)> = BTreeSet::new();
    let mut makers: BTreeMap<String, usize> = BTreeMap::new();
    let mut shared: Option<BTreeSet<String>> = None;
    let mut count = 0;
    for error in errors {
        let Some((given, wanted)) = types(error) else {
            return true;
        };
        if fits_partly(&given, &wanted) {
            return false;
        }
        let Some(source) = sources.read(&error.path) else {
            return false;
        };
        let Some(at) = source::offset(source, error.spot) else {
            return false;
        };
        let start = match &cause.origin {
            Origin::Declared { name, .. } if error.spot.column == 1 => {
                let number = error.message.split_once("Argument ");
                let number = number.and_then(|(_, text)| text.split(' ').next()?.parse().ok());
                source::argument_of(source, at, name, number.unwrap_or(1))
            }
            _ => Some(at),
        };
        if let Some(maker) = start.and_then(|at| source::maker(source, at, Subject::Whole)) {
            *makers.entry(maker.to_owned()).or_default() += 1;
        }
        let line = || source[at..].lines().next().unwrap_or_default().trim();
        let argument = start.map_or_else(line, |start| source::argument(source, start));
        let names: BTreeSet<_> = source::names(argument).map(str::to_owned).collect();
        count += 1;
        let repeats = if names.is_empty() { count } else { 0 };
        arguments.insert((argument.to_owned(), repeats));
        shared = Some(match shared {
            Some(shared) => shared.intersection(&names).cloned().collect(),
            None => names,
        });
    }
    let shared = shared.unwrap_or_default();
    arguments.len() >= SMALLEST
        && makers.values().all(|errors| errors * 2 <= count)
        && shared.iter().all(|name| matches!(&**name, "self" | "this"))
}

/// Whether some of the values that a type allows would fit.
fn fits_partly(given: &str, wanted: &str) -> bool {
    let members: BTreeSet<_> = wanted.split(" | ").collect();
    if given.contains(" | ") && given.split(" | ").any(|member| members.contains(member)) {
        return true;
    }
    let words =
        |text: &str| -> BTreeSet<_> { source::words(text).map(str::to_lowercase).collect() };
    let (given, wanted) = (words(given), words(wanted));
    NOTHING.iter().any(|nothing| given.contains(*nothing)) && !given.is_disjoint(&wanted)
}

/// Returns the type of an argument and that of its parameter.
fn types(error: &Place) -> Option<(String, String)> {
    let text = error.text();
    if let Some((_, Clue::Argument { given, wanted, .. })) =
        clues::read(Language::of(&error.path)?, &text)
    {
        return Some((given.to_owned(), wanted.to_owned()));
    }
    let (_, types) = text.split_once("expected ")?;
    let (wanted, given) = types.split_once("found ")?;
    Some((given.to_owned(), wanted.to_owned()))
}
