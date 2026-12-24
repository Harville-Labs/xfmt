use super::{Parsed, refuse};
use crate::swift::tree::{Child, Id, Node, Tree};

/// How many operators that group to the right may follow each other.
const MAX_CHAIN: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Neither,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Assignment,
    FunctionArrow,
    Ternary,
    Default,
    LogicalDisjunction,
    LogicalConjunction,
    Comparison,
    NilCoalescing,
    Casting,
    RangeFormation,
    Addition,
    Multiplication,
    BitwiseShift,
}

impl Group {
    fn side(self) -> Side {
        match self {
            Self::Assignment | Self::FunctionArrow | Self::Ternary | Self::NilCoalescing => {
                Side::Right
            }
            Self::LogicalDisjunction
            | Self::LogicalConjunction
            | Self::Addition
            | Self::Multiplication => Side::Left,
            _ => Side::Neither,
        }
    }

    fn is_below(self, other: Self) -> bool {
        let is_related = self != Self::Default || other as u8 <= Self::Ternary as u8;
        let is_related =
            is_related && (other != Self::Default || self as u8 <= Self::Ternary as u8);
        is_related && (self as u8) < other as u8
    }

    fn of(operator: &str) -> Option<Self> {
        Some(match operator {
            "<<" | "&<<" | ">>" | "&>>" => Self::BitwiseShift,
            "*" | "&*" | "/" | "%" | "&" => Self::Multiplication,
            "+" | "&+" | "-" | "&-" | "|" | "^" => Self::Addition,
            "..." | "..<" => Self::RangeFormation,
            "??" => Self::NilCoalescing,
            "<" | "<=" | ">" | ">=" | "==" | "!=" | "===" | "!==" | "~=" => Self::Comparison,
            "&&" => Self::LogicalConjunction,
            "||" => Self::LogicalDisjunction,
            "*=" | "&*=" | "/=" | "%=" | "+=" | "&+=" | "-=" | "&-=" | "<<=" | "&<<=" | ">>="
            | "&>>=" | "&=" | "^=" | "|=" => Self::Assignment,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy)]
struct Bound {
    group: Group,
    is_strict: bool,
}

/// Groups operands and operators the way Swift's own operators bind.
pub(super) fn fold(tree: &mut Tree, source: &str, elements: &[Child]) -> Parsed<Child> {
    let mut folder = Folder {
        tree,
        source,
        rest: &elements[1..],
        depth: 0,
    };
    let mut left = elements[0];
    while !folder.rest.is_empty() {
        left = folder.fold(left, None)?;
    }
    Ok(left)
}

struct Folder<'a> {
    tree: &'a mut Tree,
    source: &'a str,
    rest: &'a [Child],
    depth: usize,
}

impl Folder<'_> {
    fn group(&self, operator: Child) -> Option<Group> {
        let node = operator.as_node()?;
        match self.tree.kind(node) {
            Node::PendingTernary => Some(Group::Ternary),
            Node::PendingAs | Node::PendingIs => Some(Group::Casting),
            Node::ArrowOperator => Some(Group::FunctionArrow),
            Node::Assignment => Some(Group::Assignment),
            _ => Group::of(self.tree.tokens[self.tree.first(node) as usize].text(self.source)),
        }
    }

    fn accepts(&self, bound: Option<Bound>, operator: Child) -> bool {
        let Some(bound) = bound else {
            return true;
        };
        match self.group(operator) {
            None => false,
            Some(group) if group == bound.group => !bound.is_strict,
            Some(group) => bound.group.is_below(group),
        }
    }

    fn side(&self, first: Option<Group>, second: Option<Group>) -> (Side, bool) {
        let (Some(first), Some(second)) = (first, second) else {
            return (Side::Neither, false);
        };
        if first == second {
            (first.side(), true)
        } else if first.is_below(second) {
            (Side::Right, false)
        } else if second.is_below(first) {
            (Side::Left, false)
        } else {
            (Side::Neither, false)
        }
    }

    fn fold(&mut self, mut left: Child, bound: Option<Bound>) -> Parsed<Child> {
        self.depth += 1;
        if self.depth > MAX_CHAIN {
            return refuse(0, "an expression has too many operators");
        }
        'again: while let [first, second, rest @ ..] = self.rest {
            if !self.accepts(bound, *first) {
                break;
            }
            let (mut operator, mut right) = (*first, *second);
            self.rest = rest;
            while let [next, operand, rest @ ..] = self.rest {
                if !self.accepts(bound, *next) {
                    break;
                }
                let group = self.group(operator);
                let (side, is_same) = self.side(group, self.group(*next));
                match (side, group) {
                    (Side::Left, _) => {
                        left = self.join(left, operator, right);
                        (operator, right) = (*next, *operand);
                        self.rest = rest;
                    }
                    (Side::Right, Some(group)) => {
                        let bound = Bound {
                            group,
                            is_strict: !is_same,
                        };
                        right = self.fold(right, Some(bound))?;
                        if is_same {
                            left = self.join(left, operator, right);
                            continue 'again;
                        }
                    }
                    _ => {
                        left = self.join(left, operator, right);
                        continue 'again;
                    }
                }
            }
            left = self.join(left, operator, right);
        }
        self.depth -= 1;
        Ok(left)
    }

    fn join(&mut self, left: Child, operator: Child, right: Child) -> Child {
        let mut effects: Vec<Id> = Vec::new();
        let mut operand = left;
        while let Some(node) = operand.as_node().filter(|node| {
            matches!(
                self.tree.kind(*node),
                Node::Try | Node::Await | Node::Unsafe
            )
        }) {
            effects.push(node);
            operand = *self.tree.children(node).last().unwrap_or(&operand);
        }
        let mut joined = self.join_plain(operand, operator, right);
        for effect in effects.into_iter().rev() {
            self.tree.replace_last(effect, joined);
            joined = Child::node(effect);
        }
        joined
    }

    fn join_plain(&mut self, left: Child, operator: Child, right: Child) -> Child {
        let kind = operator.as_node().map(|node| self.tree.kind(node));
        let node = match kind {
            Some(Node::PendingTernary) => Node::Ternary,
            Some(Node::PendingAs) => Node::As,
            Some(Node::PendingIs) => Node::Is,
            _ => return self.tree.add(Node::Infix, &[left, operator, right]),
        };
        let mut children = vec![left];
        if let Some(operator) = operator.as_node() {
            children.extend_from_slice(self.tree.children(operator));
        }
        children.push(right);
        self.tree.add(node, &children)
    }
}
