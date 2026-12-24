use crate::{
    Rule,
    code::{Code, word},
};

use super::{Analysis, Language};

const ARGUMENT: &str = "Put parentheses around this macro argument. Otherwise an argument such as `a + b` is split by the operators around it.";
const BODY: &str = "Put parentheses around the whole macro. Otherwise operators next to it take only a part of it.";
const INCLUDE: &str = "This file is already included above. Delete the second one.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Include {
    section: usize,
    hash: u64,
    token: usize,
}

impl Analysis<'_> {
    pub(super) fn check_directive(&mut self, index: usize) {
        match self.code(index + 1) {
            word::DEFINE => {
                self.state.definitions += 1;
                self.check_macro(index + 2);
            }
            word::UNDEF => self.state.definitions += 1,
            word::IF | word::IFDEF | word::IFNDEF => {
                self.state.sections += 1;
                let section = self.state.sections;
                self.state.open_sections.push(section);
                self.check_disabled_section(index);
            }
            word::ELSE | word::ELIF => {
                self.state.sections += 1;
                if let Some(open) = self.state.open_sections.last_mut() {
                    *open = self.state.sections;
                }
            }
            word::ENDIF => {
                self.state.open_sections.pop();
            }
            word::PRAGMA => self.check_pragma(index),
            word::INCLUDE => self.note_include(index + 2),
            _ => {}
        }
    }

    fn note_include(&mut self, start: usize) {
        let end = self.end_of_line(start);
        if start == end || self.code(start).is_word() {
            return;
        }
        let path = &self.input.source[self.tokens[start].start()..self.tokens[end - 1].end()];
        let name = path.trim_ascii_end();
        let is_header = [&b".h\""[..], b".h>", b".hpp\"", b".hpp>", b".hh\""]
            .iter()
            .any(|ending| name.ends_with(ending))
            || (name.ends_with(b">") && !name.contains(&b'.'));
        if !is_header {
            return;
        }
        let mut hash = self.state.definitions;
        for piece in name.chunks(16) {
            hash = (hash.rotate_left(5) ^ self.interner.hash(piece)).wrapping_mul(0x100_0000_01B3);
        }
        let section = self.state.open_sections.last().copied().unwrap_or(0);
        self.state.includes.push(Include {
            section,
            hash,
            token: start,
        });
    }

    pub(super) fn check_includes(&mut self) {
        let mut includes = std::mem::take(&mut self.state.includes);
        includes.sort_unstable();
        for pair in includes.windows(2) {
            if pair[0].section == pair[1].section && pair[0].hash == pair[1].hash {
                self.report(Rule::DuplicateInclude, pair[1].token, INCLUDE);
            }
        }
    }

    pub(super) fn end_of_line(&self, start: usize) -> usize {
        let mut end = start;
        while end < self.tokens.len() && !self.starts_line(end) {
            end += 1;
        }
        end
    }

    fn check_macro(&mut self, name: usize) {
        let end = self.end_of_line(name);
        let has_parameters = name + 1 < end
            && self.code(name + 1).is(b'(')
            && self.tokens[name].end() == self.tokens[name + 1].start();
        let mut body = name + 1;
        if has_parameters {
            while body < end && !self.code(body).is(b')') {
                body += 1;
            }
            body += 1;
        }
        let parameters = name + 2..(body.max(name + 3) - 1);
        let is_parameter = |code: Code| {
            has_parameters && code.is_word() && {
                parameters.clone().take(16).any(|at| self.code(at) == code)
            }
        };
        let argument =
            (body..end).find(|&at| is_parameter(self.code(at)) && self.is_split(at, body, end));
        if let Some(argument) = argument {
            self.report(Rule::MacroParentheses, argument, ARGUMENT);
            return;
        }
        if self.is_bare_expression(body, end, &is_parameter) {
            self.report(Rule::MacroParentheses, name, BODY);
        }
    }

    /// Whether an operator next to a macro argument could take only a part of it.
    fn is_split(&self, at: usize, start: usize, end: usize) -> bool {
        let is_binary = |width: usize, operator: usize, left: usize, right: usize| {
            left >= start
                && right < end
                && self.operator_width(operator) == Some(width)
                && self.ends_operand(left)
                && self.starts_value(right)
        };
        let after = [1, 2]
            .iter()
            .any(|&width| is_binary(width, at + 1, at, at + 1 + width));
        let before = [1, 2]
            .iter()
            .any(|&width| at > start + width && is_binary(width, at - width, at - width - 1, at));
        if at > start && self.is_member(at) {
            return false;
        }
        let is_pasted = (at > start && self.previous(at).is(b'#')) || self.code(at + 1).is(b'#');
        (after || before) && !is_pasted
    }

    /// The length of a binary operator that can't also be part of a type.
    fn operator_width(&self, at: usize) -> Option<usize> {
        let (code, next) = (self.code(at), self.code(at + 1));
        let is_doubled = next == code && self.tokens[at].end() == self.tokens[at + 1].start();
        if matches!(
            code,
            Code::EQUAL | Code::NOT_EQUAL | Code::AT_MOST | Code::AT_LEAST
        ) {
            return Some(1);
        }
        if is_doubled {
            let is_shift = code.is_any(b"<>");
            let is_logic = code.is(b'|') || (code.is(b'&') && self.language == Language::C);
            return (is_shift || is_logic).then_some(2);
        }
        let is_plain = code.is_any(b"+-/%^|")
            || (code.is(b'&') && self.language == Language::C && !self.previous(at).is(b')'));
        let is_product =
            code.is(b'*') && (self.previous(at) == Code::NUMBER || next == Code::NUMBER);
        (is_plain || is_product).then_some(1)
    }

    fn ends_operand(&self, at: usize) -> bool {
        let code = self.code(at);
        let is_keyword = matches!(code, word::RETURN | word::CASE | word::CONST | word::STRUCT);
        (code.is_word() && !is_keyword) || code == Code::NUMBER || code.is_any(b")]")
    }

    fn starts_value(&self, at: usize) -> bool {
        let code = self.code(at);
        code.is_word() || code == Code::NUMBER || code.is(b'(')
    }

    /// Whether a macro is nothing but an expression with an operator outside any parentheses.
    fn is_bare_expression(
        &self,
        body: usize,
        end: usize,
        is_parameter: &impl Fn(Code) -> bool,
    ) -> bool {
        let mut depth = 0usize;
        let mut has_operator = false;
        let mut at = body;
        while at < end {
            let code = self.code(at);
            if code.is_any(b"([") {
                depth += 1;
            } else if code.is_any(b")]") {
                depth = depth.saturating_sub(1);
            } else if code.is_any(b"{};#,") && (depth == 0 || !code.is(b',')) || code.is(b'=') {
                return false;
            } else if depth == 0 {
                let width = self.operator_width(at);
                if let Some(width) = width
                    && at > body
                    && at + width < end
                {
                    if !self.ends_operand(at - 1) || !self.starts_value(at + width) {
                        return false;
                    }
                    has_operator = true;
                    at += width;
                    continue;
                }
                let is_constant =
                    code.is_word() && !self.text(at).bytes().any(|byte| byte.is_ascii_lowercase());
                if !is_constant && !is_parameter(code) && code != Code::NUMBER {
                    return false;
                }
            }
            at += 1;
        }
        has_operator
    }
}
