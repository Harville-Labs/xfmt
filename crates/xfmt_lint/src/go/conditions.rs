use xfmt_format::go::{At, Id, Kind, List, Node};

use super::Check;
use crate::Rule;

const NAN: &str = "Nothing equals NaN, not even NaN itself. Use `math.IsNaN(...)`.";
const NEEDLESS: &str =
    "This condition already is the `bool` that you want. Return it, or its opposite with `!`.";
/// The most branches that are compared with each other.
const MOST_BRANCHES: usize = 64;

impl Check<'_> {
    pub(super) fn check_operands(&mut self, id: Id, left: Id, operator: At, right: Id) {
        let kind = self.kind(operator);
        let is_equality = matches!(kind, Kind::Equal | Kind::NotEqual);
        if is_equality {
            let is_nan = |side| self.call(side).is_some_and(|call| call.is("math", "NaN"));
            if is_nan(left) || is_nan(right) {
                self.report(Rule::NanComparison, id, NAN);
                return;
            }
        }
        let repeats = is_equality
            || matches!(
                kind,
                Kind::Less
                    | Kind::LessEqual
                    | Kind::Greater
                    | Kind::GreaterEqual
                    | Kind::LogicalAnd
                    | Kind::LogicalOr
                    | Kind::Minus
                    | Kind::Slash
                    | Kind::Percent
                    | Kind::And
                    | Kind::Or
                    | Kind::Caret
                    | Kind::AndNot
            );
        let is_fixed = |side| self.tree().node(side) == Node::Literal;
        let checks_for_nan = is_equality && self.name(left).is_some();
        if repeats
            && !is_fixed(left)
            && !checks_for_nan
            && self.is_same(left, right)
            && !self.has_effects(left)
        {
            let operator = self.text(operator);
            let message = format!(
                "Both sides of `{operator}` are the same. Compare with the value you meant, or drop one side."
            );
            self.report(Rule::SameOperands, id, message);
        }
    }

    pub(super) fn check_if(&mut self, id: Id) {
        let Node::If {
            condition,
            body,
            otherwise,
            ..
        } = self.tree().node(id)
        else {
            return;
        };
        self.check_switched_off(id, condition);
        let Some(otherwise) = otherwise else {
            self.check_empty_if(id, condition, body);
            return;
        };
        match self.tree().node(otherwise) {
            Node::Block(list) => {
                if !list.is_empty() && self.is_same(body, otherwise) {
                    let message = "Both branches do the same. Fix the one that is wrong, or drop the condition.";
                    self.report(Rule::IdenticalBranches, id, message);
                }
            }
            _ => self.check_chain(condition, otherwise),
        }
    }

    /// Reports an `else if` below that repeats this condition.
    fn check_chain(&mut self, condition: Id, otherwise: Id) {
        if self.has_effects(condition) {
            return;
        }
        let mut next = Some(otherwise);
        for _ in 0..MOST_BRANCHES {
            let Some(id) = next else { return };
            let Node::If {
                setup: None,
                condition: other,
                otherwise,
                ..
            } = self.tree().node(id)
            else {
                return;
            };
            if self.is_same(condition, other) {
                self.report_repeated(other);
                return;
            }
            next = otherwise;
        }
    }

    fn report_repeated(&mut self, condition: Id) {
        let message = "An earlier branch already has this condition, so this one never runs. Fix the condition, or delete the branch.";
        self.report(Rule::DuplicateCase, condition, message);
    }

    pub(super) fn check_switch(&mut self, body: Id) {
        let Node::Block(list) = self.tree().node(body) else {
            return;
        };
        let mut seen: Vec<Id> = Vec::new();
        for &branch in self.items(list) {
            let Node::Case { values, .. } = self.tree().node(branch) else {
                continue;
            };
            for &value in self.items(values) {
                if seen.len() >= MOST_BRANCHES || self.has_effects(value) {
                    continue;
                }
                if seen.iter().any(|&other| self.is_same(other, value)) {
                    self.report_repeated(value);
                } else {
                    seen.push(value);
                }
            }
        }
    }

    pub(super) fn check_self_assignment(&mut self, id: Id, left: List, right: List) {
        let (&[left], &[right]) = (self.items(left), self.items(right)) else {
            return;
        };
        let is_plain = self.tree().last(left).index() + 2 == self.tree().first(right).index();
        let operator = &self.file.tokens()[self.tree().last(left).index() + 1];
        if is_plain
            && operator.kind == Kind::Assign
            && !self.has_effects(left)
            && self.is_same(left, right)
        {
            let message =
                "This sets a variable to itself. Assign the value you meant, or delete the line.";
            self.report(Rule::SelfAssignment, id, message);
        }
    }

    /// Returns the value in `{ return true }` or `return true`.
    fn returned_bool(&self, id: Id) -> Option<&str> {
        let mut id = id;
        if let Node::Block(list) = self.tree().node(id) {
            let &[statement] = self.items(list) else {
                return None;
            };
            id = statement;
        }
        let Node::Return(values) = self.tree().node(id) else {
            return None;
        };
        let &[value] = self.items(values) else {
            return None;
        };
        self.name(value)
            .filter(|name| matches!(*name, "true" | "false"))
    }

    /// Reports a function that is only `if a { return true }` and `return false`.
    pub(super) fn check_needless_bool(&mut self, list: List) {
        let (first, other) = match *self.items(list) {
            [first] => (first, None),
            [first, last] => (first, Some(last)),
            _ => return,
        };
        let Node::If {
            setup: None,
            body,
            otherwise,
            ..
        } = self.tree().node(first)
        else {
            return;
        };
        let Some(other) = otherwise.xor(other) else {
            return;
        };
        let pair = (self.returned_bool(body), self.returned_bool(other));
        let is_opposite = matches!(
            pair,
            (Some("true"), Some("false")) | (Some("false"), Some("true"))
        );
        let start = self.start(body);
        let end = self.start(other) + self.source_of(other).len();
        if is_opposite && !self.source[start..end].contains("//") {
            self.report(Rule::NeedlessBool, first, NEEDLESS);
        }
    }
}
