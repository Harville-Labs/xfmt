//! Which Go functions return an error, and which calls drop what they return.

use crate::{
    code::{Code, word},
    token::Token,
};

use super::{Spot, code_at, cut, name_hash};

/// A function, method or field that can be called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Callable {
    pub name: u32,
    /// The type that has it. It is `None` for a function.
    pub holder: Option<u32>,
    /// Whether an `error` is its last result.
    pub returns_error: bool,
    /// Whether that error can be something else than `nil`.
    pub may_fail: bool,
}

/// Where a called function is declared. Names and paths are hashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// The package of the caller, as a function.
    Package,
    /// The package with this path, as a function.
    Import(u32),
    /// A type in the package of the caller.
    Type(u32),
    /// A type in the package with this path.
    ImportedType(u32, u32),
    /// A type that the file doesn't tell. The method is one that only its package can call.
    Unknown,
}

/// A call whose result nothing takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dropped {
    pub spot: Spot,
    pub on: Holder,
    pub name: u32,
    /// Whether it runs later, after `go` or `defer`.
    pub is_waiting: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Results {
    pub callables: Vec<Callable>,
    pub dropped: Vec<Dropped>,
}

impl Results {
    pub(super) fn cut(&mut self) {
        cut(&mut self.callables);
        cut(&mut self.dropped);
    }
}

/// Adds the methods of an interface, or the fields of a struct that hold a function.
pub(super) fn members(
    source: &[u8],
    tokens: &[Token],
    keyword: usize,
    callables: &mut Vec<Callable>,
) {
    if !code_at(tokens, keyword + 1).is(b'{') {
        return;
    }
    let name = keyword.checked_sub(1).map(|at| tokens[at]);
    let name = name.filter(|name| name.code().is_word());
    let holder = name.map_or(0, |name| name_hash(name.text(source)));
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(keyword + 1) {
        let code = token.code();
        if code.opens() {
            depth += 1;
        } else if code.closes() {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return;
            }
        }
        if depth > 1 || !code.is_word() || !starts_member(tokens, index) {
            continue;
        }
        let parameters = index + 1 + usize::from(code_at(tokens, index + 1) == word::FUNC);
        let found = results(source, tokens, parameters);
        callables.extend(found.map(|(returns_error, _)| Callable {
            name: name_hash(token.text(source)),
            holder: Some(holder),
            returns_error,
            may_fail: returns_error,
        }));
    }
}

fn starts_member(tokens: &[Token], index: usize) -> bool {
    tokens[index].starts_line() || code_at(tokens, index - 1).is_any(b"{;")
}

/// Reads a function or method from its `func`.
pub(super) fn function(source: &[u8], tokens: &[Token], keyword: usize) -> Option<Callable> {
    let mut name = keyword + 1;
    let mut holder = None;
    if code_at(tokens, name).is(b'(') {
        let end = closing(tokens, name)?;
        let receiver = &tokens[name + 1..end];
        let generics = receiver.iter().position(|token| token.code().is(b'['));
        let of = receiver[..generics.unwrap_or(receiver.len())].last()?;
        holder = Some(name_hash(of.text(source)));
        name = end + 1;
    }
    let mut parameters = name + 1;
    if code_at(tokens, parameters).is(b'[') {
        parameters = closing(tokens, parameters)? + 1;
    }
    let (returns_error, body) = results(source, tokens, parameters)?;
    Some(Callable {
        name: name_hash(tokens.get(name)?.text(source)),
        holder,
        returns_error,
        may_fail: returns_error && may_fail(source, tokens, body),
    })
}

/// Whether the last result after some parameters is an `error`, and the token after the results.
fn results(source: &[u8], tokens: &[Token], parameters: usize) -> Option<(bool, usize)> {
    if !code_at(tokens, parameters).is(b'(') {
        return None;
    }
    let start = closing(tokens, parameters)? + 1;
    let is_error = |at: usize| tokens[at].text(source) == b"error";
    if tokens.get(start).is_none_or(Token::starts_line) {
        return Some((false, start));
    }
    if !code_at(tokens, start).is(b'(') {
        return Some((is_error(start), start + 1));
    }
    let end = closing(tokens, start)?;
    let last = end - 1;
    let before = code_at(tokens, last - 1);
    let is_whole = before.is_any(b"(,") || (before.is_word() && !is_channel(source, tokens, last));
    let holds_function = tokens[start..last]
        .iter()
        .any(|token| token.code() == word::FUNC);
    let returns_error = last > start && is_error(last) && is_whole && !holds_function;
    Some((returns_error, end + 1))
}

/// Whether a function whose body starts here can return something else than `nil` as its error. One
/// that is only declared, such as in assembly, counts too.
fn may_fail(source: &[u8], tokens: &[Token], body: usize) -> bool {
    let Some(end) = closing(tokens, body).filter(|_| code_at(tokens, body).is(b'{')) else {
        return true;
    };
    let sets_result = || {
        let result = code_at(tokens, body.saturating_sub(3));
        let mut inside = tokens[body..end].iter();
        result.is_word() && inside.any(|token| token.code() == result)
    };
    let mut in_return = false;
    let mut returns_result = false;
    for pair in tokens[body..=end].windows(2) {
        in_return |= pair[0].code() == word::RETURN;
        if in_return && (pair[1].starts_line() || pair[1].code().is(b'}')) {
            in_return = false;
            if pair[0].code() == word::RETURN {
                returns_result = true;
            } else if pair[0].text(source) != b"nil" {
                return true;
            }
        }
    }
    returns_result && sets_result()
}

fn is_channel(source: &[u8], tokens: &[Token], value: usize) -> bool {
    tokens[value - 1].text(source) == b"chan"
}

fn closing(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        let code: Code = token.code();
        if code.opens() {
            depth += 1;
        } else if code.closes() {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}
