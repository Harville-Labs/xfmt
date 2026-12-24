use xfmt_format::swift::{Id, Kind, Node};

use super::Check;
use crate::Rule;

const EMPTY: &str = "This block is empty. Write its body, or delete the branch.";
const COLLAPSIBLE: &str = "Join the two conditions with `,` to save a level of indentation.";
const LONELY: &str =
    "This `else` holds only an `if`. Write `else if` to save a level of indentation.";
const NEEDLESS: &str = "Use the condition itself, or its opposite with `!`, instead of choosing between `true` and `false`.";
const NAN: &str = "Nothing equals NaN, not even NaN itself. Use `.isNaN`.";
const SAME_BRANCHES: &str =
    "Both branches do the same. Fix the one that is wrong, or drop the condition.";
const REPEATED: &str = "An earlier branch already has this condition, so this one never runs. Fix the condition, or delete the branch.";
/// Operators that give a useless result when both sides are the same.
const REPEATS: &[&str] = &[
    "==", "!=", "===", "!==", "<", "<=", ">", ">=", "&&", "||", "-", "/", "%", "&", "|", "^",
];
/// The most branches that are compared with each other.
const MOST_BRANCHES: usize = 64;

impl Check<'_> {
    pub(super) fn check_infix(&mut self, id: Id) {
        let &[left, operator, right] = self.nodes(id).as_slice() else {
            return;
        };
        if self.tree.is(operator, Node::Assignment) {
            return;
        }
        let operator = self.source_of(operator);
        let is_equality = matches!(operator, "==" | "!=");
        let is_nan = |side| {
            let text = self.source_of(side);
            text == ".nan" || matches!(text, "Double.nan" | "Float.nan" | "CGFloat.nan")
        };
        if is_equality && (is_nan(left) || is_nan(right)) {
            self.report(Rule::NanComparison, id, NAN);
            return;
        }
        let checks_for_nan = is_equality && self.tree.is(left, Node::Reference);
        let is_fixed = matches!(self.tree.kind(left), Node::Literal | Node::StringLiteral);
        if REPEATS.contains(&operator)
            && !checks_for_nan
            && !is_fixed
            && !self.place.holds_test_code
            && self.is_same(left, right)
            && !self.has_effects(left)
        {
            let message = format!(
                "Both sides of `{operator}` are the same. Compare with the value you meant, or drop one side."
            );
            self.report(Rule::SameOperands, id, message);
        }
    }

    pub(super) fn check_if(&mut self, id: Id) {
        let nodes = self.nodes(id);
        let &[conditions, body, ref otherwise @ ..] = nodes.as_slice() else {
            return;
        };
        self.check_switched_off(id, conditions);
        let is_statement = self.tree.parent_is(id, Node::ExpressionStmt);
        let is_else_if = self.tree.parent_is(id, Node::IfExpr);
        let Some(&otherwise) = otherwise.first() else {
            let is_empty = self.statements(body).is_empty() && !self.has_comment(body);
            if is_empty && !self.place.holds_test_code {
                self.report(Rule::EmptyBlock, id, EMPTY);
            } else if is_statement && !is_else_if {
                self.check_nested_if(id, conditions, body);
            }
            return;
        };
        if self.tree.is(otherwise, Node::IfExpr) {
            self.check_chain(conditions, otherwise);
            return;
        }
        if !self.statements(body).is_empty() && self.is_same(body, otherwise) {
            self.report(Rule::IdenticalBranches, id, SAME_BRANCHES);
        }
        if (is_statement || is_else_if)
            && !self.has_comment(otherwise)
            && self.only_if(otherwise).is_some()
        {
            self.report(Rule::CollapsibleIf, otherwise, LONELY);
        }
    }

    /// The `if` that a block holds and nothing else.
    fn only_if(&self, block: Id) -> Option<Id> {
        let &[item] = self.statements(block).as_slice() else {
            return None;
        };
        self.inner(item)
            .filter(|&inner| self.tree.is(inner, Node::IfExpr))
    }

    fn check_nested_if(&mut self, id: Id, conditions: Id, body: Id) {
        let Some(inner) = self.only_if(body) else {
            return;
        };
        let has_else = self.tree.nodes(inner).nth(2).is_some();
        let between = self.start(self.tree.first(body))..self.start(self.tree.first(inner));
        let is_available = |list| self.source_of(list).starts_with('#');
        if !has_else
            && !self.text.has_comment(between)
            && !is_available(conditions)
            && !self.tree.nodes(inner).next().is_some_and(is_available)
        {
            self.report(Rule::CollapsibleIf, id, COLLAPSIBLE);
        }
    }

    /// Reports an `else if` below that repeats this condition.
    fn check_chain(&mut self, conditions: Id, otherwise: Id) {
        if self.has_effects(conditions) {
            return;
        }
        let mut next = otherwise;
        for _ in 0..MOST_BRANCHES {
            if !self.tree.is(next, Node::IfExpr) {
                return;
            }
            let mut nodes = self.tree.nodes(next);
            let Some(other) = nodes.next() else { return };
            if self.is_same(conditions, other) {
                self.report(Rule::DuplicateCase, other, REPEATED);
                return;
            }
            let Some(last) = nodes.nth(1) else { return };
            next = last;
        }
    }

    pub(super) fn check_switch(&mut self, id: Id) {
        let Some(cases) = self.tree.child(id, Node::SwitchCaseList) else {
            return;
        };
        let mut seen: Vec<Id> = Vec::new();
        for case in self.nodes(cases) {
            let label = self.tree.child(case, Node::CaseLabel);
            let items = label.and_then(|label| self.tree.child(label, Node::CaseItemList));
            for item in items.map(|items| self.nodes(items)).unwrap_or_default() {
                let mut nodes = self.tree.nodes(item);
                let Some(pattern) = nodes.next() else {
                    continue;
                };
                if nodes.next().is_some() || seen.len() >= MOST_BRANCHES {
                    continue;
                }
                if seen.iter().any(|&other| self.is_same(other, pattern)) {
                    self.report(Rule::DuplicateCase, pattern, REPEATED);
                } else {
                    seen.push(pattern);
                }
            }
        }
    }

    pub(super) fn check_ternary(&mut self, id: Id) {
        let &[_, yes, no] = self.nodes(id).as_slice() else {
            return;
        };
        if is_opposite(self.source_of(yes), self.source_of(no)) {
            self.report(Rule::NeedlessBool, id, NEEDLESS);
        } else if self.is_same(yes, no) && !self.has_effects(yes) {
            self.report(Rule::IdenticalBranches, id, SAME_BRANCHES);
        }
    }

    /// Reports `if a { return true }` with `return false` behind it or in its `else`.
    pub(super) fn check_needless_bool(&mut self, list: Id) {
        let items = self.nodes(list);
        let (first, after) = match *items.as_slice() {
            [first] => (first, None),
            [first, last] => (first, Some(last)),
            _ => return,
        };
        let Some(branch) = self
            .inner(first)
            .filter(|&inner| self.tree.is(inner, Node::IfExpr))
        else {
            return;
        };
        let nodes = self.nodes(branch);
        let (conditions, body, otherwise) = match *nodes.as_slice() {
            [conditions, body] => (conditions, body, None),
            [conditions, body, otherwise] => (conditions, body, Some(otherwise)),
            _ => return,
        };
        let is_plain = matches!(self.nodes(conditions).as_slice(), &[condition]
        if self.tree.nodes(condition).next().is_some_and(|value| !matches!(
            self.tree.kind(value),
            Node::BindingCondition | Node::MatchingCondition | Node::AvailabilityCondition
        )));
        let returned = |block: Option<Id>| {
            let &[item] = self.statements(block?).as_slice() else {
                return None;
            };
            self.returned(item)
        };
        let other = match (otherwise, after) {
            (Some(_), None) => returned(otherwise),
            (None, Some(last)) => self.returned(last),
            _ => return,
        };
        let is_opposite =
            matches!((returned(Some(body)), other), (Some(yes), Some(no)) if is_opposite(yes, no));
        if is_plain && is_opposite && !self.has_comment(list) {
            self.report(Rule::NeedlessBool, branch, NEEDLESS);
        }
    }

    fn returned(&self, item: Id) -> Option<&str> {
        let statement = self.inner(item)?;
        let is_return = self.tree.is(statement, Node::ReturnStmt)
            && !self.tree.has_token(statement, Kind::Semicolon);
        let value = is_return.then(|| self.tree.nodes(statement).next())??;
        Some(self.source_of(value))
    }
}

fn is_opposite(yes: &str, no: &str) -> bool {
    matches!((yes, no), ("true", "false") | ("false", "true"))
}
