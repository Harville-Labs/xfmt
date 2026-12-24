//! Finds functions that stand next to an older or newer version of themselves.

use std::collections::HashSet;

use crate::{
    code::{Code, word},
    token::{Token, close_within},
};

use super::{Script, Spot, Spots, code_at};

const LONGEST_PARAMETERS: usize = 512;
const AGES: &[&str] = &["old", "new", "legacy", "deprecated", "bak"];
/// Words that are about the function itself and not about what it works on.
const RETIRED: &[&str] = &["legacy", "deprecated"];

/// A function whose name says that it is a version of another one in the same file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub spot: Spot,
    pub name: String,
    /// The name of the other one, if this is the same function under a second name.
    pub alias_of: Option<String>,
}

struct Function {
    at: usize,
    /// The function that it is only another name for.
    target: Option<Code>,
}

pub(super) fn read(script: Script, tokens: &[Token]) -> Vec<Version> {
    let text = |index: usize| {
        let name = tokens
            .get(index)
            .map_or(&b""[..], |token| token.text(script.source));
        std::str::from_utf8(name).unwrap_or_default()
    };
    let is_python = script.syntax.name == "Python";
    let functions: Vec<Function> = (0..tokens.len())
        .filter(|&index| is_outermost(script.source, &tokens[index]))
        .filter_map(|index| function(tokens, index, is_python))
        .collect();
    let own = || functions.iter().filter(|found| found.target.is_none());
    let names: HashSet<Vec<String>> = own().map(|found| words(text(found.at))).collect();
    let codes: HashSet<Code> = own().map(|found| code_at(tokens, found.at)).collect();
    let mut spots = Spots::new(script.source, script.start);
    let versions = functions
        .iter()
        .filter(|function| is_version(text(function.at).as_bytes()));
    versions
        .filter_map(|function| {
            let name = text(function.at);
            let is_version = match function.target {
                Some(target) => is_named_old(&words(name)) && codes.contains(&target),
                None => has_base(&words(name), &names),
            };
            let is_leftover = is_version && !is_decorated(script.source, tokens, function.at);
            is_leftover.then(|| Version {
                spot: spots.locate(tokens[function.at].start()),
                name: name.to_owned(),
                alias_of: function.target.map(|_| text(function.at + 2).to_owned()),
            })
        })
        .collect()
}

/// Whether a name can be that of a version. It is quick, as it is asked for every word of a file.
pub(super) fn is_version(name: &[u8]) -> bool {
    let start = name.iter().position(|&byte| byte != b'_');
    let name = &name[start.unwrap_or(name.len())..];
    let (Some(first), Some(last)) = (name.first(), name.last()) else {
        return false;
    };
    let is_age = |part: Option<&[u8]>, age: &str| {
        part.is_some_and(|part| part.eq_ignore_ascii_case(age.as_bytes()))
    };
    let ends = |age: &&str| {
        let start = name.len().checked_sub(age.len());
        is_age(start.and_then(|start| name.get(start..)), age)
    };
    match last.to_ascii_lowercase() {
        b'2' | b'3' => return name.len() > 2 && matches!(name[name.len() - 2], b'v' | b'V'),
        b'd' | b'w' | b'y' | b'k' if AGES.iter().any(ends) => return true,
        _ => {}
    }
    matches!(first.to_ascii_lowercase(), b'o' | b'l' | b'd')
        && AGES.iter().any(|age| is_age(name.get(..age.len()), age))
}

fn is_outermost(source: &[u8], token: &Token) -> bool {
    token.starts_line()
        && token
            .start()
            .checked_sub(1)
            .is_none_or(|at| source[at] == b'\n')
}

/// Whether the line above registers what follows, for example as a route of an API.
fn is_decorated(source: &[u8], tokens: &[Token], name: usize) -> bool {
    let start = (0..name).rev().find(|&at| tokens[at].starts_line());
    let mut lines = tokens[..start.unwrap_or(name)]
        .iter()
        .rev()
        .take(LONGEST_PARAMETERS);
    let line = lines.find(|token| is_outermost(source, token) && !token.code().closes());
    line.is_some_and(|token| token.code().is(b'@'))
}

/// The function that a line declares, or the second name that it gives to one.
fn function(tokens: &[Token], line: usize, is_python: bool) -> Option<Function> {
    let code = |index: usize| code_at(tokens, index);
    let mut at = line;
    while matches!(code(at), word::EXPORT | word::DEFAULT | word::ASYNC) {
        at += 1;
    }
    match code(at) {
        word::DEF | word::FUNCTION => {
            let at = at + 1;
            return code(at).is_word().then_some(Function { at, target: None });
        }
        word::CONST if !is_python => at += 1,
        _ if !is_python => return None,
        _ => {}
    }
    if !code(at).is_word() || !code(at + 1).is(b'=') {
        return None;
    }
    let value = at + 2;
    let ends = code(value + 1).is(b';') || tokens.get(value + 1).is_none_or(Token::starts_line);
    if code(value).is_word() && ends {
        return Some(Function {
            at,
            target: Some(code(value)),
        });
    }
    let open = value + usize::from(code(value) == word::ASYNC);
    let is_function = code(open) == word::FUNCTION
        || (code(open).is(b'(')
            && close_within(tokens, open, LONGEST_PARAMETERS)
                .is_some_and(|close| code(close + 1) == Code::ARROW || code(close + 1).is(b':')));
    (is_function && !is_python).then_some(Function { at, target: None })
}

/// Whether the function that a name is a version of is there too.
fn has_base(words: &[String], names: &HashSet<Vec<String>>) -> bool {
    let ([first, after @ ..], [before @ .., last]) = (words, words) else {
        return false;
    };
    if is_number(last) {
        let numbered = [before, &["v1".to_owned()]].concat();
        return names.contains(before) && !names.contains(&numbered);
    }
    let is_aged = AGES.contains(&last.as_str()) && before.len() > 1;
    let is_retired = RETIRED.contains(&first.as_str());
    (is_aged && names.contains(before)) || (is_retired && names.contains(after))
}

/// Whether a word counts versions. Higher numbers are mostly those of a protocol, as in `uuid_v4`.
fn is_number(word: &str) -> bool {
    matches!(word, "v2" | "v3")
}

fn is_named_old(words: &[String]) -> bool {
    let is_old = |word: Option<&String>| {
        word.is_some_and(|word| matches!(word.as_str(), "old" | "legacy" | "deprecated"))
    };
    words.len() > 1 && (is_old(words.first()) || is_old(words.last()))
}

/// The words of `someName` or `some_name`, in lowercase.
fn words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut starts = true;
    let mut was_lowercase = false;
    for letter in name.chars() {
        if letter == '_' {
            starts = true;
            continue;
        }
        if starts || (letter.is_ascii_uppercase() && was_lowercase) {
            words.push(String::new());
        }
        if let Some(word) = words.last_mut() {
            word.extend(letter.to_lowercase());
        }
        starts = false;
        was_lowercase = !letter.is_ascii_uppercase();
    }
    words
}
