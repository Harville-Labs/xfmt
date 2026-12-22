use super::{
    super::{
        layout::{Group, When},
        node::{Kind, NONE, Node},
    },
    Writer,
};

impl Writer<'_> {
    /// Writes members and indexes that no call ends, without going deep for a long run of them.
    pub(super) fn member(&mut self, id: u32, _node: &Node) {
        let mut links = vec![id];
        loop {
            let at = links[links.len() - 1];
            let node = self.tree.get(at);
            let object = node.a;
            let is_link = matches!(
                self.kind(object),
                Some(Kind::Member | Kind::Index | Kind::NonNull | Kind::Instantiation)
            );
            let needs_parentheses = {
                let child = self.tree.get(object);
                self.is_object_wrapped(at, child)
            };
            if !is_link || needs_parentheses {
                break;
            }
            links.push(object);
        }
        let allows_break = self.allows_member_break();
        let is_assigned = matches!(
            self.parent_kind(),
            Some(Kind::Declarator | Kind::Assignment)
        );
        for (index, &link) in links.iter().enumerate().rev() {
            let node = self.get(link);
            if index + 1 == links.len() {
                self.path.push(link);
                self.node(node.a);
                self.path.pop();
            }
            self.path.push(link);
            let is_inner_name = self.is(node.a, Kind::Name)
                && index > 0
                && matches!(
                    self.kind(links[index - 1]),
                    Some(Kind::Member | Kind::Index)
                );
            let is_plain = node.kind != Kind::Member
                || !allows_break
                || is_assigned && index == 0 && self.is_call_with_arguments(node.a)
                || self.is(node.a, Kind::Name) && !is_inner_name;
            if is_plain {
                self.link_tail(&node);
            } else {
                self.group(Group::Fits, |w| {
                    w.doc.indent(When::ALWAYS);
                    w.doc.line(false, When::ALWAYS);
                    w.link_tail(&node);
                    w.doc.dedent(When::ALWAYS);
                });
            }
            self.path.pop();
        }
    }

    fn is_call_with_arguments(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        node.kind == Kind::Call && self.tree.get(node.c).a != NONE
    }

    fn is_object_wrapped(&self, parent: u32, _child: &Node) -> bool {
        self.tree
            .get(parent)
            .has(super::super::node::flag::CUT_CHAIN)
    }

    /// Whether a long member access here may continue on the next line.
    fn allows_member_break(&self) -> bool {
        let mut child = self.path.last().copied().unwrap_or(NONE);
        for &id in self.path.iter().rev().skip(1) {
            let node = self.tree.get(id);
            let inner = std::mem::replace(&mut child, id);
            match node.kind {
                Kind::Member | Kind::Index | Kind::NonNull | Kind::Instantiation => {}
                Kind::New | Kind::Call => return node.a != inner,
                Kind::Assignment => return self.is(node.a, Kind::Name),
                _ => return true,
            }
        }
        true
    }
}
