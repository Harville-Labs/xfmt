use xfmt_format::luau::{Id, Kind, Node};

use super::Check;
use crate::{Rule, interner::WordSet, proof::SWITCHED_OFF};

const ALWAYS: &str = "This condition never changes. Fix it, or keep only the code that runs.";
const EMPTY: &str = "This block is empty. Write its body, or delete the branch.";
const REPEATED: &str = "An earlier branch already has this condition, so this one never runs. Fix the condition, or delete the branch.";
const SAME: &str = "Both branches do the same. Fix the one that is wrong, or drop the condition.";
const ITSELF: &str =
    "This sets a variable to itself. Assign the value you meant, or delete the line.";

impl<'a> Check<'a> {
    pub(super) fn check_if(&mut self, id: Id) {
        let clauses = self.tree.children(id);
        let mut conditions = WordSet::default();
        for &clause in clauses {
            self.check_empty(clause);
            if !self.tree.is(clause, Node::IfClause) {
                continue;
            }
            self.check_constant(clause);
            let condition = self.tree.children(clause)[0];
            let text = self.source_of(condition);
            if !self.has_effects(condition) && !conditions.insert(text) {
                self.report(Rule::DuplicateCase, condition, REPEATED);
            }
        }
        if let &[first, second] = clauses
            && self.tree.is(second, Node::ElseClause)
        {
            let block = |clause| self.tree.children(clause)[self.tree.children(clause).len() - 1];
            self.check_branches(id, block(first), block(second));
        }
    }

    /// Reports a branch without code. The next clause, or `end`, comes right after it.
    fn check_empty(&mut self, clause: Id) {
        let tokens = self.tree.tokens_of(clause);
        let block = self.tree.children(clause).last();
        let is_empty = block.is_some_and(|&block| self.tree.children(block).is_empty());
        if is_empty && !self.has_comment(tokens.end - 1..tokens.end) {
            self.report(Rule::EmptyBlock, clause, EMPTY);
        }
    }

    fn check_branches(&mut self, id: Id, left: Id, right: Id) {
        let is_empty = self.tree.is_empty(left);
        if !is_empty && self.is_same(left, right) && !self.has_comment(self.tree.tokens_of(id)) {
            self.report(Rule::IdenticalBranches, id, SAME);
        }
    }

    pub(super) fn check_choice(&mut self, id: Id) {
        let parts = self.tree.children(id);
        for condition in parts[..parts.len() - 1].iter().step_by(2) {
            self.check_condition(*condition, false);
        }
        if let &[_, left, right] = parts {
            self.check_branches(id, left, right);
        }
    }

    pub(super) fn check_constant(&mut self, id: Id) {
        let is_loop = self.tree.is(id, Node::While);
        self.check_condition(self.tree.children(id)[0], is_loop);
    }

    fn check_condition(&mut self, condition: Id, is_loop: bool) {
        if !self.tree.is(condition, Node::Literal) {
            return;
        }
        let is_off = matches!(
            self.kind_of(self.tree.tokens_of(condition).start),
            Kind::False | Kind::Nil
        );
        if is_off {
            self.report(Rule::ConstantCondition, condition, SWITCHED_OFF);
        } else if !is_loop {
            self.report(Rule::ConstantCondition, condition, ALWAYS);
        }
    }

    pub(super) fn check_operands(&mut self, id: Id) {
        for pair in self.tree.children(id).windows(2) {
            let operator = self.tree.tokens_of(pair[1]).start - 1;
            let repeats = matches!(
                self.kind_of(operator),
                Kind::And
                    | Kind::Or
                    | Kind::Less
                    | Kind::LessEqual
                    | Kind::Greater
                    | Kind::GreaterEqual
            );
            let is_fixed = self.tree.is(pair[0], Node::Literal);
            if repeats && !is_fixed && self.is_same(pair[0], pair[1]) && !self.has_effects(pair[0])
            {
                let operator = self.word(operator);
                let message = format!(
                    "Both sides of `{operator}` are the same. Compare with the value you meant, or drop one side."
                );
                self.report(Rule::SameOperands, pair[0], message);
            }
        }
    }

    pub(super) fn check_assignment(&mut self, id: Id) {
        let sides = self.tree.children(id);
        let (&[target], &[value]) = (self.tree.children(sides[0]), self.tree.children(sides[1]))
        else {
            return;
        };
        if self.tree.is(target, Node::Name) && self.is_same(target, value) {
            self.report(Rule::SelfAssignment, id, ITSELF);
        }
    }

    fn source_of(&self, id: Id) -> &'a str {
        let (first, last) = (self.tree.first(id), self.tree.last(id));
        &self.source[first.start as usize..last.end as usize]
    }
}
