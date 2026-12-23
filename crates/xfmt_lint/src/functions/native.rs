use crate::code::{Code, word};

use super::{
    Reader,
    parts::{Bracket, Header, Phase},
};

impl Reader<'_> {
    pub(super) fn native_parameters(&mut self, close: usize, bracket: &Bracket) {
        let depth = self.brackets.len();
        if !self.functions.is_empty() || self.header.is_some_and(|header| header.depth <= depth) {
            return;
        }
        let Some(name) = bracket.at.checked_sub(1) else {
            return;
        };
        let code = self.code(name);
        if !code.is_word() || is_control(code) || self.previous(name).is_any(b"=@") {
            return;
        }
        self.header = Some(Header {
            name,
            depth,
            is_named: true,
            is_inherited: false,
            parameters: Some(self.count(close, bracket)),
            phase: Phase::AfterParameters,
        });
    }

    /// Follows the words between the parameters and the body.
    pub(super) fn native_word(&mut self, index: usize) {
        let depth = self.brackets.len();
        let phase = match self.text(index) {
            b"const" | b"noexcept" | b"final" | b"mutable" | b"volatile" | b"try" | b"async" => {
                return;
            }
            b"override" => {
                if let Some(header) = &mut self.header {
                    header.is_inherited = true;
                }
                return;
            }
            b"throws" | b"where" | b"requires" => Phase::Type,
            text if text.iter().all(|byte| !byte.is_ascii_lowercase()) => return,
            _ => {
                let is_over = self.header.is_some_and(|header| {
                    header.depth == depth && header.phase == Phase::AfterParameters
                });
                if is_over {
                    self.header = None;
                }
                return;
            }
        };
        if let Some(header) = &mut self.header
            && header.depth == depth
        {
            header.phase = phase;
        }
    }

    pub(super) fn continues_native_header(&mut self, index: usize, code: Code) -> bool {
        let Some(header) = &mut self.header else {
            return false;
        };
        if code.is(b';') {
            return false;
        }
        if header.phase != Phase::AfterParameters {
            return true;
        }
        if code == Code::ARROW {
            header.phase = Phase::Type;
        } else if code.is(b':') {
            header.phase = Phase::Initializers;
            return !self.previous(index).is(b':');
        } else {
            return code.is(b'&');
        }
        true
    }
}

fn is_control(code: Code) -> bool {
    matches!(
        code,
        word::IF
            | word::FOR
            | word::WHILE
            | word::SWITCH
            | word::CATCH
            | word::RETURN
            | word::USING
    )
}
