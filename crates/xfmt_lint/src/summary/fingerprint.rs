use crate::{
    code::{Code, word},
    interner::{fold, stable_hash},
    token::Token,
};

use super::{
    Function, Script, Spot,
    bindings::Binder,
    code_at,
    names::{Names, may_be_variable, short},
    outline::Body,
};

const FEWEST_TOKENS: usize = 20;
const CHANGED: u64 = 0x9E37_79B9_7F4A_7C15;
const LINE: u64 = 0xD6E8_FEB8_6659_FD93;

/// Reduces functions to numbers, so that copies can be found by comparing those.
#[derive(Default)]
pub(super) struct Fingerprints {
    /// For each name, the function that it was last seen in and its place in the order there.
    order: Vec<(u32, u32)>,
    /// For each name, the last function that binds it.
    bound: Vec<u32>,
    functions: u32,
}

impl Fingerprints {
    pub(super) fn take(
        &mut self,
        script: &Script,
        tokens: &[Token],
        names: &Names,
        body: &Body,
    ) -> Option<Function> {
        if body.end.saturating_sub(body.start) < FEWEST_TOKENS {
            return None;
        }
        self.functions += 1;
        let language = script.syntax.name;
        let is_python = language == "Python";
        let base = tokens[body.start].indent(script.source);
        let binder = Binder {
            source: script.source,
            tokens,
            language,
        };
        binder.read(body, |code| {
            let index = code.0 as usize;
            if index >= self.bound.len() {
                self.bound.resize(index + 1, 0);
            }
            self.bound[index] = self.functions;
        });
        let has_receiver = language == "Go" && code_at(tokens, body.name - 1).is(b')');
        let is_lua_value =
            matches!(language, "Luau" | "Lua") && code_at(tokens, body.name + 1).is(b'=');
        let mut uses_self = has_receiver;
        let mut found = 0;
        let mut shape = 0;
        let mut size = 0;
        let mut statements = 0;
        let mut depth = 0usize;
        for index in body.start..body.end {
            let token = tokens[index];
            let code = token.code();
            if code.is(b';') || (code.is(b',') && code_at(tokens, index + 1).closes()) {
                continue;
            }
            size += 1;
            if token.starts_line() && depth == 0 && !code.closes() {
                statements += 1;
                if is_python {
                    let indent = token.indent(script.source).wrapping_sub(base) as u64;
                    shape = fold(shape ^ indent, LINE);
                }
            }
            if code.is_any(b"([") {
                depth += 1;
            } else if code.is_any(b")]") {
                depth = depth.saturating_sub(1);
            }
            if !code.is_word() {
                let value = if code.is_string() {
                    stable_hash(without_quotes(token.text(script.source)))
                } else if code == Code::NUMBER || code == Code::UPDATE {
                    stable_hash(token.text(script.source))
                } else {
                    u64::from(code.0)
                };
                shape = fold(shape ^ value, CHANGED);
                continue;
            }
            let name = names.of(code);
            uses_self |= name.is_self;
            let calls_itself = !has_receiver
                && !is_lua_value
                && code == tokens[body.name].code()
                && !self.is_bound(code)
                && !code_at(tokens, index - 1).is(b'.');
            let value = if calls_itself {
                1
            } else if self.is_bound(code)
                && is_variable(tokens, index, depth, language)
                && may_be_variable(token.text(script.source))
            {
                self.position(code, &mut found)
            } else {
                name.hash
            };
            shape = fold(shape ^ value, CHANGED);
        }
        let role = role(script, tokens, body, uses_self);
        is_long(role, size, statements).then(|| Function {
            spot: Spot { line: 1, column: 1 },
            last_line: 0,
            name: short(names.of(tokens[body.name].code()).hash),
            shape,
        })
    }

    fn is_bound(&self, code: Code) -> bool {
        self.bound.get(code.0 as usize) == Some(&self.functions)
    }

    /// The place of a name in the order in which a function first uses its names.
    fn position(&mut self, code: Code, found: &mut u32) -> u64 {
        let index = code.0 as usize;
        if index >= self.order.len() {
            self.order.resize(index + 1, (0, 0));
        }
        let entry = &mut self.order[index];
        if entry.0 != self.functions {
            *found += 1;
            *entry = (self.functions, *found);
        }
        u64::from(entry.1) + 1
    }
}

/// What a function belongs to.
#[derive(Clone, Copy)]
enum Role {
    /// It stands on its own.
    Free,
    /// It uses the object that it is called on.
    Method,
    /// It sets up an object.
    Constructor,
}

fn role(script: &Script, tokens: &[Token], body: &Body, uses_self: bool) -> Role {
    let name = &tokens[body.name];
    let is_lua = matches!(script.syntax.name, "Luau" | "Lua");
    let name_text = name.text(script.source);
    if matches!(name_text, b"__init__" | b"constructor" | b"init")
        || (is_lua && name_text == b"new")
    {
        return Role::Constructor;
    }
    match class_before(tokens, body.name) {
        Some(class) if class == name.code() => Role::Constructor,
        None if !uses_self => Role::Free,
        _ => Role::Method,
    }
}

/// Whether a function is long enough for a copy of it to be a mistake, rather than how such a
/// function has to look.
fn is_long(role: Role, tokens: usize, statements: usize) -> bool {
    match role {
        Role::Free => tokens >= 40 || (tokens >= FEWEST_TOKENS && statements >= 3),
        Role::Method => tokens >= 60,
        Role::Constructor => false,
    }
}

/// Whether a name stands where a variable can, and not for a member, a call or a key.
fn is_variable(tokens: &[Token], index: usize, depth: usize, language: &str) -> bool {
    let before = index
        .checked_sub(1)
        .map_or(Code::NONE, |before| code_at(tokens, before));
    let after = code_at(tokens, index + 1);
    let follows_colons = before.is(b':') && index > 1 && code_at(tokens, index - 2).is(b':');
    let precedes_colons = after.is(b':') && code_at(tokens, index + 2).is(b':');
    let is_lua = matches!(language, "Luau" | "Lua");
    let is_member = before.is(b'.')
        || (is_lua && before.is(b':'))
        || (before == Code::ARROW && matches!(language, "C" | "C++" | "Rust"));
    let is_key = (after.is(b':') && before.is_any(b"{,"))
        || (is_lua && after.is(b'=') && before.is_any(b"{,;"))
        || (language == "Python" && depth > 0 && after.is(b'=') && before.is_any(b"(,"));
    let is_called = after.is(b'!') || before == word::NEW;
    !(is_member || follows_colons || precedes_colons || is_key || is_called)
}

/// The class in a name such as `Class::method`.
fn class_before(tokens: &[Token], name: usize) -> Option<Code> {
    let colons = tokens.get(name.checked_sub(2)?..name)?;
    let are_colons = colons.iter().all(|token| token.code().is(b':'));
    are_colons.then(|| code_at(tokens, name.saturating_sub(3)))
}

fn without_quotes(text: &[u8]) -> &[u8] {
    let is_quote = |byte: &u8| matches!(byte, b'"' | b'\'' | b'`');
    let start = text.iter().position(is_quote).map_or(0, |at| at + 1);
    let end = text.iter().rposition(is_quote).unwrap_or(text.len());
    text.get(start..end).unwrap_or(text)
}
