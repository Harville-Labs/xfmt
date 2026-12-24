use super::Stream;
use crate::swift::{
    item::{BreakKind, Item},
    token::Kind,
    tree::{Id, NONE, Node},
};

const CONTEXTUAL: Item = BreakKind::Contextual.tight();

impl Stream<'_> {
    /// The node that a call, a member or an `#if` in a chain comes after.
    fn chain_base(&self, node: Id) -> Option<Id> {
        let is_link = matches!(
            self.tree.kind(node),
            Node::MemberAccess | Node::PostfixIfConfig | Node::Call | Node::SubscriptCall
        );
        let base = self.tree.children(node).first()?.as_node()?;
        (is_link && !self.tree.is(base, Node::IfConfigDecl)).then_some(base)
    }

    fn is_call(&self, node: Id) -> bool {
        matches!(self.tree.kind(node), Node::Call | Node::SubscriptCall)
    }

    /// Notes where a chain of members and calls can break, once for the whole chain.
    pub(super) fn chain(&mut self, root: Id) {
        if self.notes.has_breaks[root as usize] {
            return;
        }
        let tree = self.tree;
        let mut spine = vec![root];
        loop {
            let node = spine[spine.len() - 1];
            self.notes.has_breaks[node as usize] = true;
            let base = self.chain_base(node);
            match tree.kind(node) {
                Node::MemberAccess
                    if base.is_some()
                        && !tree.parent(node).is_some_and(|parent| self.is_call(parent)) =>
                {
                    self.before(self.punctuation(node, Kind::Period), &[CONTEXTUAL]);
                }
                Node::PostfixIfConfig if base.is_some() => self.chain_condition(node),
                _ => {}
            }
            match base {
                Some(base) => spine.push(base),
                None => break,
            }
        }
        for node in spine.into_iter().rev() {
            self.chain_link(node, node == root);
        }
    }

    fn chain_condition(&mut self, node: Id) {
        self.before(self.first(node), &[Item::ContextStart]);
        self.after(self.last(node), &[Item::ContextEnd]);
        let Some(config) = self.child(node, Node::IfConfigDecl) else {
            return;
        };
        let tree = self.tree;
        for clause in tree.nodes(config) {
            self.before(self.first(clause), &[CONTEXTUAL]);
        }
        let end = self.punctuation(config, Kind::PoundEndif);
        self.before(end, &[CONTEXTUAL]);
        self.after(end, &[BreakKind::Same.tight()]);
    }

    fn chain_link(&mut self, node: Id, is_root: bool) {
        let (mut first, last) = (self.first(node), self.last(node));
        match self.tree.kind(node) {
            Node::PostfixIfConfig if self.chain_base(node).is_some() => return,
            Node::MemberAccess if !is_root => return,
            Node::Call | Node::SubscriptCall => {
                let called = self.chain_base(node);
                if let Some(member) =
                    called.filter(|called| self.tree.is(*called, Node::MemberAccess))
                {
                    let period = self.punctuation(member, Kind::Period);
                    let kind = if self.is_in_chain_condition {
                        BreakKind::Same
                    } else {
                        BreakKind::Contextual
                    };
                    if self.chain_base(member).is_some() {
                        self.before(period, &[kind.tight()]);
                    }
                    self.before(period, &[Item::ContextStart]);
                    self.after(last, &[Item::ContextEnd]);
                    if !is_root {
                        return;
                    }
                }
            }
            _ => {}
        }
        if first == NONE {
            first = last;
        }
        self.before(first, &[Item::ContextStart]);
        self.after(last, &[Item::ContextEnd]);
    }
}
