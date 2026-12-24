use xfmt_format::go::{Id, Kind, List, Node};

use super::{Check, Step};
use crate::Rule;

const DEFER: &str = "`defer` runs when the function returns, not when the round ends, so a long loop keeps everything open. Move the body into a function, or close it at the end of the round.";
const UNREACHABLE: &str =
    "This code never runs, because the line above always leaves. Delete it, or fix the line above.";
const WAIT_GROUP: &str = "`Wait` may return before this goroutine has called `Add`. Call `Add` before `go`, or use `wg.Go(...)`.";
const DEFERRED_LOCK: &str = "This locks again when the function returns, which hangs. It was probably meant to be `defer ...Unlock()`.";
const SINGLE: &str = "This loop always stops in its first round. Use an `if`, or fix the condition that should let it go on.";

const LONGEST_ROUND: usize = 1024;

impl Check<'_> {
    /// Reports a `defer` that waits for the function when the end of the round was meant. The
    /// `rest` is this statement and those after it in the block.
    fn check_defer(&mut self, step: Step, statement: Id, rest: &[Id]) {
        let Node::Defer(value) = self.tree().node(statement) else {
            return;
        };
        let Some(&last) = rest.last() else { return };
        if !step.in_loop || self.always_leaves(last) || self.place.holds_test_code {
            return;
        }
        let Some(call) = self.call(value) else { return };
        let frees = matches!(call.name, "Close" | "Rollback")
            || call.name.to_ascii_lowercase().ends_with("cancel");
        if frees && !self.outlives_round(statement, last) {
            self.report(Rule::DeferInLoop, statement, DEFER);
        }
    }

    /// Whether the code between two statements keeps something for after this round, because it
    /// adds to a list or a map or starts a goroutine.
    fn outlives_round(&self, first: Id, last: Id) -> bool {
        let (first, last) = (
            self.tree().first(first).index(),
            self.tree().last(last).index(),
        );
        let tokens = &self.file.tokens()[first..=last];
        tokens.windows(2).take(LONGEST_ROUND).any(|pair| {
            let text = &self.source[pair[0].start as usize..pair[0].end as usize];
            text == "append"
                || pair[0].kind == Kind::Go
                || (pair[0].kind == Kind::CloseBracket && pair[1].kind == Kind::Assign)
        })
    }

    /// Reports `defer a.Lock()` right after `a.Lock()`.
    fn check_deferred_lock(&mut self, statement: Id, before: Option<Id>) {
        let (Node::Defer(value), Some(before)) = (self.tree().node(statement), before) else {
            return;
        };
        let Node::Expression(before) = self.tree().node(before) else {
            return;
        };
        let Some(call) = self.call(value) else { return };
        let is_lock = matches!(call.name, "Lock" | "RLock") && call.arguments.is_empty();
        if is_lock && self.is_same(value, before) {
            self.report(Rule::DeferredLock, statement, DEFERRED_LOCK);
        }
    }

    pub(super) fn check_wait_group(&mut self, call: Id) {
        let Node::Call { function, .. } = self.tree().node(call) else {
            return;
        };
        let Node::Function { body, .. } = self.tree().node(function) else {
            return;
        };
        let Node::Block(list) = self.tree().node(body) else {
            return;
        };
        let Some(&first) = self.items(list).first() else {
            return;
        };
        let Node::Expression(value) = self.tree().node(first) else {
            return;
        };
        let Some(call) = self.call(value) else { return };
        let is_group = call.target.is_some_and(|target| {
            let name = self.source_of(target).to_ascii_lowercase();
            name.ends_with("wg") || name.ends_with("waitgroup")
        });
        if is_group && call.name == "Add" {
            self.report(Rule::LateWaitGroup, first, WAIT_GROUP);
        }
    }

    /// Whether nothing after this statement in the same block can run.
    fn always_leaves(&self, statement: Id) -> bool {
        match self.tree().node(statement) {
            Node::Return(_) => true,
            Node::Branch(_) => self.kind(self.tree().first(statement)) != Kind::Fallthrough,
            Node::Expression(value) => self
                .call(value)
                .is_some_and(|call| call.target.is_none() && call.name == "panic"),
            _ => false,
        }
    }

    pub(super) fn check_block(&mut self, step: Step, list: List) {
        let items = self.items(list);
        let mut has_left = false;
        for (index, &statement) in items.iter().enumerate() {
            let before = index.checked_sub(1).map(|index| items[index]);
            self.check_defer(step, statement, &items[index..]);
            self.check_deferred_lock(statement, before);
            self.check_fixed_wait(step, before, &items[index..]);
            self.check_replaced_error(before, statement);
            self.check_dropped_errors(statement, items.get(index + 1).copied());
            if matches!(self.tree().node(statement), Node::Labeled { .. }) {
                has_left = false;
            } else if has_left && !matches!(self.tree().node(statement), Node::Empty { .. }) {
                self.report(Rule::Unreachable, statement, UNREACHABLE);
                has_left = false;
            } else {
                has_left |= self.always_leaves(statement);
            }
        }
        self.check_needless_bool(list);
    }

    /// Reports a `break` at the end of a branch in a loop, which leaves the `switch` or `select`
    /// that ends there anyway. One alone in a `case` of a `switch` says that there is nothing to do.
    pub(super) fn check_last_break(&mut self, step: Step, body: List, around: &str) {
        let is_nothing =
            around == "switch" && matches!(self.items(body), &[only] if self.is_plain_break(only));
        if !step.in_loop || is_nothing {
            return;
        }
        let mut waiting: Vec<Id> = self.items(body).last().copied().into_iter().collect();
        while let Some(last) = waiting.pop() {
            match self.tree().node(last) {
                Node::Block(list) => waiting.extend(self.items(list).last()),
                Node::If {
                    body, otherwise, ..
                } => {
                    waiting.push(body);
                    waiting.extend(otherwise);
                }
                _ if self.is_plain_break(last) => {
                    let message = format!(
                        "This only leaves the `{around}`, which ends here anyway, and the loop goes on. To end the loop, give it a label and write `break loop`. Otherwise delete the line."
                    );
                    self.report(Rule::IneffectiveBreak, last, message);
                }
                _ => {}
            }
        }
    }

    fn is_plain_break(&self, statement: Id) -> bool {
        self.tree().node(statement) == Node::Branch(None)
            && self.kind(self.tree().first(statement)) == Kind::Break
    }

    /// Reports a loop whose last line always leaves it, if nothing else starts another round. A
    /// `for` without a condition, or one with several ways out, stands in for a `goto`.
    pub(super) fn check_single_iteration(&mut self, id: Id, body: Id) {
        let Node::Block(list) = self.tree().node(body) else {
            return;
        };
        let Some(&last) = self.items(list).last() else {
            return;
        };
        let leaves = match self.tree().node(last) {
            Node::Branch(None) => self.kind(self.tree().first(last)) == Kind::Break,
            Node::Branch(Some(_)) => false,
            _ => self.always_leaves(last),
        };
        if !leaves {
            return;
        }
        let (first, last) = (
            self.tree().first(body).index(),
            self.tree().last(body).index(),
        );
        let tokens = &self.file.tokens()[first..last];
        let may_go_on = tokens
            .iter()
            .any(|token| matches!(token.kind, Kind::Continue | Kind::Goto));
        let breaks = tokens
            .iter()
            .filter(|token| token.kind == Kind::Break)
            .count();
        if !may_go_on && breaks < 2 {
            self.report(Rule::SingleIteration, id, SINGLE);
        }
    }
}
