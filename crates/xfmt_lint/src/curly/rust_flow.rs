use crate::{
    Rule,
    code::{Code, word},
};

use super::Analysis;

const UNWRAP: &str = "This panics when there is no value. Return the error with `?`, or say why it can't happen with `.expect(\"...\")`.";
const SLEEP: &str = "This blocks every other task on the thread. Use the async runtime's own `sleep`, and await it.";
const LOCK: &str = "This lock is still held at an `.await` below, which can deadlock. Drop it first, or use an async lock.";
const QUESTION: &str = "Use `?`, which returns the error or `None` on its own.";
const TRUNCATE: &str = "If the file exists and is longer, its old end stays. Add `.truncate(true)`, or `.truncate(false)` if you mean to keep it.";
const IGNORED: &str =
    "Fix this test and run it, or say why it is skipped with `#[ignore = \"...\"]`.";
const LONGEST_ATTRIBUTE: usize = 32;
const LONGEST_HEADER: usize = 128;
const MAX_DEPTH: usize = 64;
const MAX_GUARDS: usize = 16;

#[derive(Debug, Clone, Copy)]
pub(super) struct Guard {
    name: Code,
    token: usize,
    block: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Function {
    Async,
    Const,
    Other,
}

impl Analysis<'_> {
    /// Notes the item below an attribute such as `#[test]` or `#[cfg(test)]`.
    pub(super) fn check_attribute(&mut self, index: usize) {
        let is_inner = self.code(index + 1).is(b'!');
        let open = index + 1 + usize::from(is_inner);
        let name = if self.code(open + 2).is(b':') {
            open + 4
        } else {
            open + 1
        };
        if self.code(name) == word::IGNORE && self.code(name + 1).is(b']') {
            self.report(Rule::SkippedTest, index, IGNORED);
            return;
        }
        self.check_allowed(index, name);
        let is_test = |code: Code| matches!(code, word::TEST | word::RSTEST | word::BENCH);
        if !is_test(self.code(name)) && self.code(name) != word::CFG {
            return;
        }
        let Some(close) = self.close_of(open).filter(|_| self.code(open).is(b'[')) else {
            return;
        };
        let words = (name..close)
            .take(LONGEST_ATTRIBUTE)
            .map(|at| self.code(at));
        let is_negated = words.clone().any(|code| code == word::NOT);
        if !words.clone().any(is_test) || is_negated || index < self.state.test_end {
            return;
        }
        if is_inner {
            self.state.test_end = self.tokens.len();
            return;
        }
        let mut at = close + 1;
        while !self.code(at).is_any(b"{;") && self.code(at) != Code::NONE {
            at = self.close_of(at).unwrap_or(at) + 1;
        }
        self.state.test_end = self.close_of(at).unwrap_or(at);
    }

    pub(super) fn check_unwrap(&mut self, index: usize) {
        let is_call = self.previous(index).is(b'.')
            && self.code(index + 1).is(b'(')
            && self.code(index + 2).is(b')');
        if is_call
            && !self.is_test(index)
            && !self.is_certain(index - 1)
            && !self.test_modules.contain(self.input.path)
        {
            self.report(Rule::Unwrap, index, UNWRAP);
        }
    }

    /// Whether the call before this dot can only fail for a reason that is worth a panic.
    fn is_certain(&self, dot: usize) -> bool {
        if !self.previous(dot).is(b')') {
            return false;
        }
        let Some(open) = self.partner(dot - 1) else {
            return false;
        };
        let name = self.text(open.saturating_sub(1));
        let arguments = open + 1..dot - 1;
        let is_poisoned = matches!(
            name,
            "lock" | "read" | "write" | "join" | "into_inner" | "get_mut"
        ) && arguments.is_empty()
            || matches!(name, "wait" | "wait_while");
        let is_fixed = open > 1
            && self.code(open - 2).is(b':')
            && !arguments.is_empty()
            && arguments.clone().all(|at| {
                self.code(at) == Code::STRING
                    || self.code(at) == Code::NUMBER
                    || self.code(at).is(b',')
            });
        let is_text =
            name == "!" && matches!(self.text(open.saturating_sub(2)), "write" | "writeln");
        let is_parsed_text = self.is_parsed_text(open);
        let is_slice = name == "try_into" && open > 2 && self.code(open - 3).is(b']');
        is_poisoned || is_fixed || is_text || is_parsed_text || is_slice || self.is_in_constant(dot)
    }

    /// Whether the call is `"...".parse()` or `"...".parse::<T>()`.
    fn is_parsed_text(&self, open: usize) -> bool {
        let mut at = open;
        if self.previous(open).is(b'>') {
            let start = open.saturating_sub(LONGEST_ATTRIBUTE);
            let generics =
                (start..open).rfind(|&at| self.code(at).is(b'<') && self.previous(at).is(b':'));
            at = generics.map_or(open, |generics| generics - 2);
        }
        at > 2 && self.text(at - 1) == "parse" && self.code(at - 3) == Code::STRING
    }

    fn is_in_constant(&self, index: usize) -> bool {
        let start = self.statement_before(index);
        start.is_some_and(|start| {
            (start..start + 4).any(|at| matches!(self.code(at), word::CONST | word::STATIC))
        })
    }

    pub(super) fn check_sleep(&mut self, index: usize) {
        let is_blocking = self.code(index + 1).is(b'(')
            && index > 3
            && self.previous(index).is(b':')
            && self.text(index - 3) == "thread"
            && !self.previous(index - 3).is(b'|')
            && !(index > 6 && self.previous(index - 6).is(b'|'));
        if is_blocking && !self.is_test(index) && self.function() == Function::Async {
            self.report(Rule::BlockingSleep, index, SLEEP);
        }
    }

    /// The kind of the innermost function, closure or async block around this token.
    fn function(&self) -> Function {
        for &open in self.open.iter().rev().take(MAX_DEPTH) {
            let mut at = open as usize;
            if self.code(at).is(b'(') {
                continue;
            }
            for _ in 0..LONGEST_HEADER {
                let before = self.previous(at);
                if before.is_any(b";{}([") || before == Code::NONE || self.text(at - 1) == "=>" {
                    break;
                }
                if before.is(b'|') {
                    return Function::Other;
                }
                if before == word::ASYNC {
                    return Function::Async;
                }
                if before == word::FN {
                    let words = [2, 3].map(|distance| self.text(at.saturating_sub(distance)));
                    return match words {
                        ["async", _] | [_, "async"] => Function::Async,
                        ["const", _] | [_, "const"] => Function::Const,
                        _ => Function::Other,
                    };
                }
                at = if before.closes() {
                    self.partner(at - 1).unwrap_or(at - 1)
                } else {
                    at - 1
                };
            }
        }
        Function::Other
    }

    pub(super) fn note_guard(&mut self, index: usize) {
        if !self.is_method_call(index) || !self.code(index + 2).is(b')') {
            return;
        }
        let after = index + 3;
        let ends =
            if self.code(after).is(b'.') && matches!(self.text(after + 1), "unwrap" | "expect") {
                self.close_of(after + 2).map(|close| close + 1)
            } else {
                None
            };
        let Some(end) = ends.filter(|&end| self.code(end).is(b';')) else {
            return;
        };
        let Some(start) = self.statement_before(end) else {
            return;
        };
        let name = start + 1 + usize::from(self.code(start + 1) == word::MUT);
        let is_kept = self.code(start) == word::LET
            && self.code(name).is_word()
            && self.code(name) != word::UNDERSCORE
            && self.code(name + 1).is(b'=')
            && !self.code(name + 2).is(b'*');
        if let Some(block) = self.enclosing()
            && is_kept
            && self.state.guards.len() < MAX_GUARDS
        {
            self.state.guards.push(Guard {
                name: self.code(name),
                token: index,
                block,
            });
        }
    }

    pub(super) fn check_await(&mut self, index: usize) {
        if self.state.guards.is_empty() || !self.previous(index).is(b'.') {
            return;
        }
        let boundary = self.open.iter().rev().take(MAX_DEPTH).find(|&&open| {
            let before = self.previous(open as usize);
            self.code(open as usize).is(b'{')
                && (before == word::ASYNC || self.text((open as usize).saturating_sub(1)) == "move")
        });
        let boundary = boundary.map_or(0, |&open| open as usize);
        let held = |guard: &Guard| guard.block >= boundary;
        let found: Vec<Guard> = self.state.guards.iter().copied().filter(held).collect();
        self.state.guards.retain(|guard| guard.block < boundary);
        for guard in found {
            if !self.is_test(guard.token) {
                self.report(Rule::LockAcrossAwait, guard.token, LOCK);
            }
        }
    }

    /// Forgets a lock that is passed on, for example to `drop`.
    pub(super) fn release_guard(&mut self, index: usize, code: Code) {
        if self.previous(index).is_any(b"(,") && self.code(index + 1).is_any(b"),") {
            self.state.guards.retain(|guard| guard.name != code);
        }
    }

    pub(super) fn close_guards(&mut self, close: usize) {
        if let Some(open) = self.partner(close) {
            self.state.guards.retain(|guard| guard.block != open);
        }
    }

    /// Checks a `return` that hands on the error or `None` of a `match` as it is.
    pub(super) fn check_question_mark(&mut self, index: usize) {
        if self.previous(index) != Code::ARROW {
            return;
        }
        let Some((open, close)) = self
            .enclosing()
            .and_then(|open| Some((open, self.close_of(open)?)))
        else {
            return;
        };
        let arm = |at: usize, names: [&str; 2]| {
            let is_whole = names.contains(&self.text(at))
                && self.code(at + 1).is(b'(')
                && self.code(at + 2).is_word()
                && self.code(at + 3).is(b')')
                && self.code(at + 4) == Code::ARROW
                && self.code(at + 5) == self.code(at + 2);
            is_whole.then_some(at + 6)
        };
        let (start, end) = if self.text(index - 2) == "None" && self.text(index + 1) == "None" {
            (index - 2, index + 2)
        } else {
            let bound = self.code(index.saturating_sub(3));
            let is_error = index > 5
                && self.text(index - 5) == "Err"
                && self.text(index + 1) == "Err"
                && self.code(index + 3) == bound;
            let mut end = index + 4;
            if self.code(end).is(b'.') && self.text(end + 1) == "into" {
                end += 4;
            }
            if !is_error || !self.code(end).is(b')') {
                return;
            }
            (index - 5, end + 1)
        };
        let end = end + usize::from(self.code(end).is(b','));
        let names = if self.text(start) == "None" {
            ["Some", "Some"]
        } else {
            ["Ok", "Ok"]
        };
        let is_first = start == open + 1;
        let other = if is_first { end } else { open + 1 };
        let Some(other_end) = arm(other, names) else {
            return;
        };
        let other_end = other_end + usize::from(self.code(other_end).is(b','));
        let is_whole = if is_first {
            other_end == close
        } else {
            other_end == start && end == close
        };
        if is_whole && !self.is_in_macro() && self.function() != Function::Const {
            self.report(Rule::QuestionMark, index, QUESTION);
        }
    }

    pub(super) fn check_truncate(&mut self, index: usize) {
        if !self.is_method_call(index) || self.code(index + 2) != word::LOWER_TRUE {
            return;
        }
        let Some(start) = self.statement_before(index) else {
            return;
        };
        let mut writes = false;
        let mut is_opened = false;
        let mut at = start;
        while at < start + LONGEST_HEADER && !self.code(at).is_any(b";}") {
            match self.text(at) {
                "truncate" | "append" | "create_new" | "custom_flags" => return,
                "write" => writes = true,
                "OpenOptions" => is_opened = true,
                _ => {}
            }
            at += 1;
        }
        if writes && is_opened && !self.is_test(index) {
            self.report(Rule::MissingTruncate, index, TRUNCATE);
        }
    }
}
