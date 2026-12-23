use crate::{
    Rule,
    code::{Code, word},
};

use super::{Analysis, Language};

const UNREACHABLE: &str = "This code never runs, because the line before it always leaves the block. Delete it or move it up.";
const DUPLICATE_CASE: &str =
    "An earlier `case` has this same value, so this one never runs. Delete it or fix the value.";
const LONGEST_CASE: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Case {
    pub(super) switch: usize,
    hash: u64,
    token: usize,
}

impl Analysis<'_> {
    pub(super) fn check_flow(&mut self, index: usize, code: Code) {
        if code.is(b'}') {
            self.close_switch(index);
            self.close_loop(index);
            return;
        }
        if !code.is_word() {
            if self.language != Language::TypeScript {
                self.check_operator(index, code);
            }
            return;
        }
        if !code.is_listed() || self.is_member(index) || self.is_key(index) {
            return;
        }
        match code {
            word::IF => {
                self.check_condition(index);
                self.check_collapsible(index);
            }
            word::WHILE => {
                self.check_assignment(index);
                self.note_loop(index);
            }
            word::FOR => self.note_loop(index),
            word::ELSE => {
                self.check_else(index);
                self.check_empty(index, index + 1);
                self.check_lonely_if(index);
            }
            word::SWITCH => self.open_switch(index),
            word::CASE | word::DEFAULT if self.is_c() => {
                self.check_fallthrough(index);
                if code == word::CASE {
                    self.note_case(index);
                }
            }
            word::CASE => self.note_case(index),
            word::RETURN | word::THROW | word::BREAK | word::CONTINUE => {
                if code == word::CONTINUE {
                    self.state.last_continue = index;
                }
                self.check_unreachable(index);
            }
            word::GOTO if self.language != Language::TypeScript => self.check_unreachable(index),
            _ => {}
        }
    }

    fn check_operator(&mut self, index: usize, code: Code) {
        let compares = matches!(
            code,
            Code::EQUAL | Code::NOT_EQUAL | Code::AT_MOST | Code::AT_LEAST
        );
        if compares || code.is_any(b"&|") {
            self.check_same_operands(index, code);
        }
    }

    fn check_unreachable(&mut self, index: usize) {
        if self.language == Language::Rust || !self.previous(index).is_any(b"{};") {
            return;
        }
        let mut at = index + 1;
        let end = loop {
            let code = self.code(at);
            if code.is(b';') {
                break at;
            }
            if self.language == Language::TypeScript && self.starts_line(at) {
                if at == index + 1 {
                    break index;
                }
                if code.is_word() {
                    return;
                }
            }
            if code == Code::NONE || code.is_any(b")]}#") {
                return;
            }
            at = if code.is_any(b"([{") {
                let Some(close) = self.close_of(at) else {
                    return;
                };
                close + 1
            } else {
                at + 1
            };
        };
        if self.ends_entity(end) {
            return;
        }
        let next = self.code(end + 1);
        let is_label = next.is_word() && self.code(end + 2).is(b':');
        let is_hoisted = matches!(
            next,
            word::FUNCTION | word::ASYNC | word::TYPE | word::INTERFACE | word::VAR | word::DECLARE
        );
        let is_expected = matches!(next, Code::NONE | word::CASE | word::DEFAULT | word::BREAK)
            || next.is_any(b"}#;[");
        if !is_label && !is_hoisted && !is_expected && !self.is_uncertain(end + 1) {
            self.report(Rule::Unreachable, end + 1, UNREACHABLE);
        }
    }

    fn ends_entity(&self, semicolon: usize) -> bool {
        let is_entity = semicolon > 2
            && self.previous(semicolon).is_word()
            && self.code(semicolon - 2).is(b'&')
            && !self.code(semicolon - 3).is(b'&');
        self.language == Language::TypeScript && is_entity
    }

    fn is_uncertain(&self, index: usize) -> bool {
        let code = self.code(index);
        let is_macro = code.is_word()
            && !self
                .text(index)
                .bytes()
                .any(|byte| byte.is_ascii_lowercase());
        let may_hold_label = matches!(code, word::FOR | word::WHILE | word::DO | word::SWITCH);
        self.language != Language::TypeScript && (is_macro || may_hold_label || code.is(b'{'))
    }

    fn open_switch(&mut self, index: usize) {
        let body = self
            .code(index + 1)
            .is(b'(')
            .then(|| self.close_of(index + 1))
            .flatten()
            .map(|close| close + 1);
        if let Some(body) = body
            && self.code(body).is(b'{')
        {
            self.cases.push(Case {
                switch: body,
                hash: 0,
                token: body,
            });
        }
    }

    fn note_case(&mut self, index: usize) {
        let Some(innermost) = self.cases.last().map(|case| case.switch) else {
            return;
        };
        let mut hash = self.directives;
        let mut at = index + 1;
        while !self.code(at).is(b':') || self.code(at + 1).is(b':') || self.code(at - 1).is(b':') {
            let code = self.code(at);
            let is_long = at > index + LONGEST_CASE;
            if is_long || code == Code::NONE || code.is_any(b"{};?") || code == Code::ARROW {
                return;
            }
            let text = self.tokens[at].text(self.input.source);
            hash = hash.rotate_left(5) ^ self.interner.hash(text);
            hash = hash.wrapping_mul(0x100_0000_01B3);
            at += 1;
        }
        self.cases.push(Case {
            switch: innermost,
            hash,
            token: index,
        });
    }

    fn close_switch(&mut self, index: usize) {
        let Some(switch) = self.cases.last().map(|case| case.switch) else {
            return;
        };
        if self.partner(index) != Some(switch) {
            return;
        }
        let first = self
            .cases
            .iter()
            .rposition(|case| case.switch != switch)
            .map_or(0, |other| other + 1);
        self.cases[first..].sort_unstable();
        for at in first + 1..self.cases.len() {
            let case = self.cases[at];
            if case.hash == self.cases[at - 1].hash {
                self.report(Rule::DuplicateCase, case.token, DUPLICATE_CASE);
            }
        }
        self.cases.truncate(first);
    }
}
