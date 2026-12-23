use crate::code::{Code, word};

use super::{
    Reader,
    parts::{Bracket, Header, Phase},
};

impl Reader<'_> {
    pub(super) fn script_parameters(&mut self, close: usize, bracket: &Bracket) {
        let next = self.code(close + 1);
        if !(next.is_any(b"{:") || next == Code::ARROW) {
            return;
        }
        let parameters = self.count(close, bracket);
        let open = bracket.at;
        let (name, is_named) = if self.code(close + 1) == Code::ARROW {
            self.name_of_value(open)
        } else {
            let before = self.previous(open);
            if before == word::FUNCTION {
                self.name_of_value(open - 1)
            } else if before.is_any(b">]") || (before.is_word() && !is_control(before)) {
                (open - 1, true)
            } else if next.is(b':') {
                self.name_of_value(open)
            } else {
                return;
            }
        };
        self.header = Some(Header {
            name,
            depth: self.brackets.len(),
            is_named,
            is_inherited: false,
            parameters: Some(parameters),
            phase: Phase::AfterParameters,
        });
    }

    /// The function whose body follows an arrow.
    pub(super) fn arrow(&mut self, index: usize) -> Option<Header> {
        let depth = self.brackets.len();
        let header = self.header.take().filter(|header| header.depth == depth);
        let header = header.or_else(|| {
            let parameter = index.checked_sub(2)?;
            let (name, is_named) = self.name_of_value(parameter);
            self.code(parameter).is_word().then_some(Header {
                name,
                depth,
                is_named,
                is_inherited: false,
                parameters: Some(1),
                phase: Phase::AfterParameters,
            })
        })?;
        (header.is_named || self.functions.is_empty()).then_some(header)
    }

    /// The name that a function gets from what stands before it, as in `name = () => {}`.
    fn name_of_value(&self, start: usize) -> (usize, bool) {
        let start = start - usize::from(self.previous(start) == word::ASYNC);
        let before = self.previous(start);
        if !before.is_any(b"=:") {
            return (start, false);
        }
        let name = start.saturating_sub(2);
        if self.code(name).is_word() {
            (name, true)
        } else {
            (start, true)
        }
    }
}

fn is_control(code: Code) -> bool {
    matches!(
        code,
        word::IF | word::FOR | word::WHILE | word::SWITCH | word::CATCH | word::WITH | word::AWAIT
    )
}
