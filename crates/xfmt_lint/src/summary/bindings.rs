use std::ops::Range;

use crate::{
    code::{Code, word},
    token::Token,
};

use super::{code_at, lua, outline::Body};

const LONGEST_PATTERN: usize = 48;

/// Words of C, C++, Java and C# that stand before a value, and not before a new name.
const STATEMENTS: &[&[u8]] = &[
    b"case",
    b"co_return",
    b"co_yield",
    b"delete",
    b"else",
    b"goto",
    b"new",
    b"return",
    b"sizeof",
    b"throw",
];

/// Finds the names that a function itself gives to its parameters and variables.
pub(super) struct Binder<'a> {
    pub(super) source: &'a [u8],
    pub(super) tokens: &'a [Token],
    pub(super) language: &'static str,
}

impl Binder<'_> {
    /// Calls `bind` for each token that names a parameter or a variable.
    pub(super) fn read(&self, body: &Body, mut bind: impl FnMut(Code)) {
        self.parameters(body.parameters.clone(), &mut bind);
        let find = match self.language {
            "Python" => Self::python,
            "TypeScript" => Self::script,
            "Go" => Self::go,
            "Luau" | "Lua" => Self::lua,
            "Rust" | "Swift" | "Kotlin" | "Zig" => Self::keyword,
            _ => Self::native,
        };
        for index in body.start..body.end {
            find(self, index, self.code(index), &mut bind);
        }
    }

    fn code(&self, index: usize) -> Code {
        code_at(self.tokens, index)
    }

    fn before(&self, index: usize) -> Code {
        index
            .checked_sub(1)
            .map_or(Code::NONE, |index| self.code(index))
    }

    /// The names in a list such as `(a, b: Type, c = 1)`, given without its brackets.
    fn parameters(&self, range: Range<usize>, bind: &mut impl FnMut(Code)) {
        let is_go = self.language == "Go";
        for index in range {
            let code = self.code(index);
            if !code.is_word() {
                continue;
            }
            let (before, after) = (self.before(index), self.code(index + 1));
            let starts_part = before.is_any(b"(,{[*&|") || before.is_word();
            if (starts_part && after.is_any(b":,)=?[]}|"))
                || (is_go && before.is_any(b"(,") && !after.is(b'.'))
            {
                bind(code);
            }
        }
    }

    /// All names in a pattern such as `{ a, b: [c] }` that starts at a token.
    fn pattern(&self, from: usize, ends: &[u8], bind: &mut impl FnMut(Code)) {
        let mut depth = 0usize;
        for index in from..from + LONGEST_PATTERN {
            let code = self.code(index);
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth = depth.saturating_sub(1);
            } else if code == Code::NONE
                || depth == 0 && (code.is_any(ends) || code == word::IN || code == word::OF)
            {
                return;
            } else if code.is_word() && !(depth > 0 && self.code(index + 1).is(b':')) {
                bind(code);
            }
        }
    }

    fn python(&self, index: usize, code: Code, bind: &mut impl FnMut(Code)) {
        let starts_line = || self.tokens[index].starts_line();
        if code == word::FOR || code == word::AS {
            self.pattern(index + 1, b":,=)]}", bind);
        } else if code == word::LAMBDA {
            self.pattern(index + 1, b":", bind);
        } else if code == Code::WALRUS {
            bind(self.before(index));
        } else if code.is_word() && starts_line() {
            let after = self.code(index + 1);
            if after.is_any(b"=:") {
                bind(code);
            } else if after.is(b',') {
                self.pattern(index, b"=:", bind);
            }
        }
    }

    fn script(&self, index: usize, code: Code, bind: &mut impl FnMut(Code)) {
        if matches!(code, word::CONST | word::LET | word::VAR) {
            self.pattern(index + 1, b"=:;", bind);
        } else if code == word::CATCH {
            bind(self.code(index + 2));
        } else if code == Code::ARROW {
            let before = self.before(index);
            if before.is_word() {
                bind(before);
            } else if before.is(b')') {
                let from = index.saturating_sub(LONGEST_PATTERN);
                let open = (from..index).rev().find(|&index| self.code(index).is(b'('));
                self.parameters(open.map_or(index, |open| open + 1)..index - 1, bind);
            }
        }
    }

    fn go(&self, index: usize, code: Code, bind: &mut impl FnMut(Code)) {
        if code == word::VAR {
            bind(self.code(index + 1));
        } else if code == Code::WALRUS {
            let mut at = index;
            while at > 0 && self.code(at - 1).is_word() {
                bind(self.code(at - 1));
                if at < 2 || !self.code(at - 2).is(b',') {
                    break;
                }
                at -= 2;
            }
        }
    }

    fn lua(&self, index: usize, _: Code, bind: &mut impl FnMut(Code)) {
        lua::bind(self.source, self.tokens, index, bind);
    }

    fn keyword(&self, index: usize, code: Code, bind: &mut impl FnMut(Code)) {
        let declares = matches!(code, word::LET | word::VAR | word::FOR | word::CONST)
            || (self.language == "Kotlin" && self.tokens[index].starts_line() && code.is_word());
        if declares {
            self.pattern(index + 1, b"=:;", bind);
        } else if code.is(b'|') && self.before(index).is_any(b"(,=") {
            self.pattern(index + 1, b"|", bind);
        }
    }

    fn native(&self, index: usize, code: Code, bind: &mut impl FnMut(Code)) {
        if !code.is_word() || !self.code(index + 1).is_any(b"=;,:[{") {
            return;
        }
        let before = self.before(index);
        let is_type = || !STATEMENTS.contains(&self.tokens[index - 1].text(self.source));
        if before.is_any(b"*&>") || (before.is_word() && is_type()) {
            bind(code);
        }
    }
}
