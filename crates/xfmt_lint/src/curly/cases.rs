use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const FALLTHROUGH: &str = "The `case` above runs on into this one. End it with `break`, or write `[[fallthrough]];` if you mean it.";
const LONGEST_CHAIN: usize = 16;

/// What happens after the last statement of a `case`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Continues,
    Leaves,
    Unknown,
}

impl Analysis<'_> {
    pub(super) fn check_fallthrough(&mut self, index: usize) {
        let before = self.previous(index);
        let is_label = self.code(index) == word::CASE || self.code(index + 1).is(b':');
        if !is_label || !before.is_any(b";}") || self.state.last_directive == index {
            return;
        }
        let Some(switch) = self.cases.last().map(|case| case.switch) else {
            return;
        };
        if self.enclosing() == Some(switch)
            && self.end_before(index) == End::Continues
            && !self.says_fallthrough(index)
        {
            self.report(Rule::Fallthrough, index, FALLTHROUGH);
        }
    }

    fn says_fallthrough(&self, index: usize) -> bool {
        let gap = self.tokens[index - 1].end()..self.tokens[index].start();
        let text = self.input.source[gap].to_ascii_lowercase();
        let says = |words: &[u8]| text.windows(words.len()).any(|part| part == words);
        says(b"fall") || says(b"no break")
    }

    fn end_before(&self, end: usize) -> End {
        let mut end = end;
        for _ in 0..LONGEST_CHAIN {
            end -= usize::from(self.previous(end).is(b';'));
            let Some(mut start) = self.statement_before(end) else {
                return End::Unknown;
            };
            while matches!(self.code(start), word::CASE | word::DEFAULT) {
                let Some(colon) = (start + 1..end).find(|&at| {
                    self.code(at).is(b':')
                        && !self.code(at + 1).is(b':')
                        && !self.previous(at).is(b':')
                }) else {
                    return End::Unknown;
                };
                start = colon + 1;
            }
            let code = self.code(start);
            match code {
                word::BREAK | word::RETURN | word::CONTINUE | word::GOTO | word::THROW => {
                    return End::Leaves;
                }
                word::IF => {
                    let is_constant = self.code(start + 1) == word::CONST;
                    return if is_constant {
                        End::Unknown
                    } else {
                        End::Continues
                    };
                }
                word::ELSE | word::WHILE | word::FOR | word::DO | word::SWITCH | word::TRY => {
                    return End::Unknown;
                }
                _ if code.is(b'{') => {
                    if self.close_of(start) != Some(end - 1) || end - 1 == start + 1 {
                        return End::Unknown;
                    }
                    end -= 1;
                }
                _ if code.is_word() => {
                    return if self.may_not_return(start, end) {
                        End::Unknown
                    } else {
                        End::Continues
                    };
                }
                _ => {
                    let is_step = code.is_any(b"+-*(");
                    return if is_step {
                        End::Continues
                    } else {
                        End::Unknown
                    };
                }
            }
        }
        End::Unknown
    }

    /// Whether the statement is a macro, or calls a function that may end the program.
    fn may_not_return(&self, start: usize, end: usize) -> bool {
        let mut called = start;
        while self.code(called + 1).is(b':') && self.code(called + 2).is(b':') {
            called += 3;
        }
        let is_call = self.code(called + 1).is(b'(');
        let is_whole = called + 1 == end
            || (is_call
                && self
                    .close_of(called + 1)
                    .is_some_and(|close| close + 1 == end));
        let name = self.text(called);
        let is_macro = !name.bytes().any(|byte| byte.is_ascii_lowercase());
        let lower = name.to_ascii_lowercase();
        let ends = [
            "abort",
            "exit",
            "fatal",
            "panic",
            "unreachable",
            "fall",
            "die",
            "fail",
            "error",
            "throw",
            "usage",
            "assert",
            "trap",
            "attribute",
            "longjmp",
            "terminate",
            "raise",
        ];
        (is_macro && (is_call || is_whole))
            || (is_whole && ends.iter().any(|word| lower.contains(word)))
            || self.code(called) == Code::NONE
    }
}
