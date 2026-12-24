use crate::{Rule, code::word};

use super::{Analysis, blocks::BlockKind};

const BROAD: &str = "This also catches typos and every other bug in the `try`. Name the exceptions you expect, or raise the error again.";
const LOST: &str = "This drops the error that was caught. Add `from error`, or `from None` if the caught one says nothing useful.";
/// Methods that end the program or the test, or that hand the error to whoever waits for it.
const PASS_ON: &[&str] = &["exit", "_exit", "fail", "skip", "set_exception"];
/// Calls that write down the error with the line it came from.
const TRACEBACKS: &[&str] = &["exception", "print_exc", "format_exc", "capture_exception"];
/// What a program raises to stop itself. Nobody sees where it came from.
const EXITS: &[&str] = &["SystemExit", "KeyboardInterrupt", "Exit", "Abort"];

/// What an `except` block does with the error.
#[derive(Debug, Clone, Default)]
pub(super) struct Caught {
    pub(super) is_broad: bool,
    pub(super) passes_on: bool,
    pub(super) logs_traceback: bool,
}

impl Analysis<'_> {
    /// Whether an `except` names a type that every error has.
    pub(super) fn is_broad(&self, at: usize, types_end: usize) -> bool {
        let is_any = |index| matches!(self.code(index), word::EXCEPTION | word::BASE_EXCEPTION);
        (at + 1..types_end).any(|index| is_any(index) && !self.code(index - 1).is(b'.'))
    }

    /// Notes that the handler around the current line lets others know of the error.
    pub(super) fn pass_error_on(&mut self) {
        let handler = self.block().around.handler;
        if let Some(block) = handler.and_then(|index| self.blocks.get_mut(index)) {
            block.caught.passes_on = true;
        }
    }

    pub(super) fn note_call_in_handler(&mut self, member: usize) {
        let Some(handler) = self.block().around.handler else {
            return;
        };
        let name = self.text(member);
        let passes_on = PASS_ON.contains(&name);
        let logs_traceback =
            TRACEBACKS.contains(&name) || self.has_argument(member + 1, "exc_info");
        if let Some(block) = self.blocks.get_mut(handler) {
            block.caught.passes_on |= passes_on;
            block.caught.logs_traceback |= logs_traceback;
        }
    }

    /// Notes that the current block is a loop that goes on for as long as the program.
    pub(super) fn serve(&mut self) {
        if let Some(block) = self.blocks.last_mut() {
            block.around.is_served = true;
        }
    }

    /// Whether `while True` or `while not stopped.is_set()` starts here.
    pub(super) fn is_endless_loop(&self, at: usize, end: usize) -> bool {
        let is_always = self.code(at + 1) == word::TRUE && at + 2 == end;
        let waits = self.code(at + 1) == word::NOT
            && (at + 2..end).any(|index| {
                self.code(index).is(b'.') && matches!(self.text(index + 1), "is_set" | "wait")
            });
        is_always || waits
    }

    pub(super) fn check_broad_catch(&mut self, except: usize, caught: &Caught) {
        let serves = caught.logs_traceback && self.block().around.is_served;
        if !caught.is_broad || caught.passes_on || serves {
            return;
        }
        let offset = self.tokens[except].start();
        let is_known = self.hidden_errors.binary_search(&offset).is_ok();
        if !is_known {
            self.report(Rule::BroadCatch, except, BROAD);
        }
    }

    /// Checks a `raise` in an `except` for the link to the error that was caught.
    pub(super) fn check_cause(&mut self, at: usize, end: usize) {
        let handler = self.block().around.handler;
        let Some(handler) = handler.and_then(|index| self.blocks.get(index)) else {
            return;
        };
        debug_assert_eq!(handler.kind, BlockKind::Except);
        let alias = handler.handler.map(|handler| handler.code);
        if at + 1 >= end || alias == Some(self.code(at + 1)) {
            return;
        }
        let mut name = None;
        let mut is_called = false;
        let mut index = at + 1;
        while index < end {
            let code = self.code(index);
            if code == word::FROM {
                return;
            }
            if code.opens() {
                is_called |= code.is(b'(') && name.is_some();
                index = self.brackets.close_of(index);
            } else if code.is_word() && !is_called {
                name = Some(index);
            }
            index += 1;
        }
        let name = name.map_or("", |name| self.text(name));
        let is_new = is_called || name.starts_with(|first: char| first.is_ascii_uppercase());
        if is_new && !EXITS.contains(&name) {
            self.report(Rule::LostCause, at, LOST);
        }
    }
}
