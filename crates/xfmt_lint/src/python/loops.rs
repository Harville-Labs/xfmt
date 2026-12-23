use std::ops::Range;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{
    Analysis,
    blocks::{BlockKind, Looping},
};

const MUTATION: &str = "This changes what the loop goes over, so the loop skips items or fails. Loop over a copy: `for a in list(b)`.";
const CLOSURE: &str = "sees the last value of the loop, because it runs after the loop ends. Pass it as a default: `lambda a=a: ...`.";
const REMOVES: &[&str] = &["remove", "pop", "popitem", "clear", "discard"];
const KEEPS: &[&str] = &["append", "add", "insert", "connect", "add_done_callback"];
const VIEWS: &[&str] = &["items", "keys", "values"];
const LONGEST_TARGET: usize = 16;
const LONGEST_LAMBDA: usize = 128;

impl Analysis<'_> {
    /// Notes what the loop that opened the current block goes over.
    pub(super) fn enter_loop(&mut self, targets: Range<usize>, value: Range<usize>) {
        let mut end = self.path_end(value.start);
        let is_view = self.code(end).is(b'(')
            && end + 2 == value.end
            && end >= value.start + 3
            && VIEWS.contains(&self.text(end - 1));
        if is_view {
            end -= 2;
        }
        let iterated = if end == value.end || is_view {
            value.start..end
        } else {
            0..0
        };
        if let Some(block) = self.blocks.last_mut() {
            block.looping = Looping { targets, iterated };
        }
    }

    /// The end of a name with members, or `from` if there is none.
    fn path_end(&self, from: usize) -> usize {
        if !self.code(from).is_python_name() {
            return from;
        }
        let mut end = from + 1;
        while self.code(end).is(b'.') {
            end += 2;
        }
        end
    }

    /// Notes a statement such as `a.remove(b)` or `del a[b]` in a loop over `a`.
    pub(super) fn note_mutation(&mut self, at: usize, statement_end: usize) {
        let iterated = self.block().looping.iterated.clone();
        let is_deletion = self.code(at) == word::DEL;
        let start = at + usize::from(is_deletion);
        if iterated.is_empty() || self.code(start) != self.code(iterated.start) {
            return;
        }
        let end = start + iterated.len();
        let removes = if is_deletion {
            self.code(end).is(b'[') && self.brackets.close_of(end) + 1 == statement_end
        } else {
            self.code(end).is(b'.')
                && self.code(end + 2).is(b'(')
                && REMOVES.contains(&self.text(end + 1))
        };
        if removes
            && self.is_same(iterated, start..end)
            && let Some(block) = self.blocks.last_mut()
        {
            block.mutation.get_or_insert(at);
        }
    }

    /// Reports a mutation when its loop ends. Code between them may still leave the loop first.
    pub(super) fn leave_mutation(&mut self, kind: BlockKind, at: usize) {
        if kind == BlockKind::Loop {
            self.report(Rule::LoopMutation, at, MUTATION);
        } else if let Some(outer) = self.blocks.last_mut() {
            outer.mutation.get_or_insert(at);
        }
    }

    /// Checks a lambda that is stored for later while a loop goes on.
    pub(super) fn check_loop_closure(&mut self, index: usize) {
        if index < 2 {
            return;
        }
        let before = self.code(index - 1);
        let is_stored = before.is(b'=') && self.code(index - 2).is(b']');
        let is_kept = before.is(b'(')
            && index > 3
            && self.code(index - 3).is(b'.')
            && KEEPS.contains(&self.text(index - 2));
        let is_listed = before.is_any(b"[{") && self.brackets.holds_comprehension(index - 1);
        if !is_stored && !is_kept && !is_listed {
            return;
        }
        let Some((body, parameters)) = self.lambda(index) else {
            return;
        };
        let targets = if is_listed {
            self.comprehension_targets(body.end)
        } else {
            self.block().looping.targets.clone()
        };
        if targets.len() > LONGEST_TARGET {
            return;
        }
        let found = body.clone().find(|&at| {
            let code = self.code(at);
            let is_read =
                code.is_python_name() && !self.code(at - 1).is(b'.') && !self.code(at + 1).is(b'=');
            let is = |mut range: Range<usize>| range.any(|other| self.code(other) == code);
            is_read && is(targets.clone()) && !is(parameters.clone())
        });
        if let Some(found) = found {
            let message = format!("`{}` {CLOSURE}", self.text(found));
            self.report(Rule::LoopClosure, found, message);
        }
    }

    /// The body and the parameters of a lambda.
    fn lambda(&self, index: usize) -> Option<(Range<usize>, Range<usize>)> {
        let last = self.tokens.len().min(index + LONGEST_LAMBDA);
        let mut colon = index + 1;
        while colon < last && !self.code(colon).is(b':') {
            colon = self.after(colon);
        }
        let mut end = colon + 1;
        while end < last {
            let code = self.code(end);
            if code.closes() || code.is_any(b",:") || code == word::FOR {
                return Some((colon + 1..end, index + 1..colon));
            }
            if self.tokens[end].starts_line() && self.code(end - 1).ends_python_operand() {
                return Some((colon + 1..end, index + 1..colon));
            }
            end = self.after(end);
        }
        (end == self.tokens.len()).then_some((colon + 1..end, index + 1..colon))
    }

    fn comprehension_targets(&self, from: usize) -> Range<usize> {
        let limit = from + LONGEST_TARGET;
        if self.code(from) != word::FOR {
            return 0..0;
        }
        let end = (from..limit).find(|&at| matches!(self.code(at), word::IN | Code::NONE));
        from + 1..end.unwrap_or(from + 1)
    }
}
