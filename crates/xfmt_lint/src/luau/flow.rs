use xfmt_format::luau::{Id, Node};

use super::Check;
use crate::Rule;

const UNREACHABLE: &str = "This code never runs, because the line before it always leaves the block. Delete it or move it up.";

impl Check<'_> {
    pub(super) fn check_flow(&mut self, block: Id) {
        for pair in self.tree.children(block).windows(2) {
            if self.leaves(pair[0]) && !self.tree.is(pair[1], Node::Label) {
                self.report(Rule::Unreachable, pair[1], UNREACHABLE);
                return;
            }
        }
    }

    /// Whether the code after a statement can't run.
    fn leaves(&self, statement: Id) -> bool {
        let children = self.tree.children(statement);
        match self.tree.kind(statement) {
            Node::Return | Node::Break | Node::Continue => true,
            Node::CallStatement => matches!(self.global_call(children[0]), Some(("error", _))),
            Node::Do => self.block_leaves(children[0]),
            Node::If => {
                let last = children.last();
                last.is_some_and(|&last| self.tree.is(last, Node::ElseClause))
                    && children.iter().all(|&clause| {
                        let block = self.tree.children(clause).last();
                        block.is_some_and(|&block| self.block_leaves(block))
                    })
            }
            Node::While => {
                let condition = self.tree.tokens_of(children[0]);
                condition.len() == 1
                    && self.word(condition.start) == "true"
                    && !self.has_break(children[1])
            }
            _ => false,
        }
    }

    fn block_leaves(&self, block: Id) -> bool {
        let last = self.tree.children(block).last();
        last.is_some_and(|&last| self.leaves(last))
    }

    /// Whether a block can end the loop around it.
    fn has_break(&self, block: Id) -> bool {
        self.tree
            .children(block)
            .iter()
            .any(|&id| match self.tree.kind(id) {
                Node::Break | Node::Goto => true,
                Node::Do | Node::If | Node::IfClause | Node::ElseClause | Node::Block => {
                    self.has_break(id)
                }
                Node::While | Node::Repeat | Node::NumericFor | Node::GenericFor => {
                    self.within(id).any(|id| self.tree.is(id, Node::Goto))
                }
                _ => false,
            })
    }
}
