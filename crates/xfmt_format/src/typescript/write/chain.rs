use std::ops::Range;

use super::{
    super::{
        layout::{BROKEN, Group, Id, When},
        node::{Kind, Node, flag},
    },
    Writer,
};

const LONGEST_SHORT_NAME: usize = 2;
const MOST_CALLS_ON_A_LINE: usize = 2;

/// A chain of members and calls. `links[0]` is what the chain starts from.
#[derive(Debug)]
struct Chain {
    links: Vec<u32>,
    head: Range<usize>,
    tail: Vec<Range<usize>>,
}

impl Writer<'_> {
    /// Writes a call on a member as a chain. Returns whether it was one.
    pub(super) fn chain(&mut self, id: u32, _node: &Node) -> bool {
        let callee = self.get(id).a;
        if !matches!(self.kind(callee), Some(Kind::Member | Kind::Index))
            || self.is_wrapped_object(id, callee)
        {
            return false;
        }
        let chain = self.split_chain(id);
        let end = self.get(id).end;
        let first_end = self.get(chain.links[0]).end;
        let has_comment = self.has_comment_before(end) && self.has_chain_comment(&chain, first_end);
        if chain.tail.len() <= 1 && !has_comment {
            self.doc.open(Group::Fits);
            for index in 0..chain.links.len() {
                self.link(&chain.links, index);
            }
            self.doc.close();
            return true;
        }
        let calls: Vec<Node> = chain.links[1..]
            .iter()
            .map(|&link| self.get(link))
            .filter(|link| link.kind == Kind::Call)
            .collect();
        let is_complex = calls.len() > MOST_CALLS_ON_A_LINE
            && calls.iter().any(|call| {
                let first = self.tree.get(call.c).a;
                !self
                    .tree
                    .list(first)
                    .all(|argument| self.is_simple_argument(argument, 0))
            });
        let has_function = calls[..calls.len() - 1].iter().any(|call| {
            let first = self.tree.get(call.c).a;
            self.tree
                .list(first)
                .any(|argument| self.is_function(argument))
        });
        let group = self.doc.open(Group::Chain);
        self.chain_groups(&chain, group, has_function);
        if has_comment || is_complex {
            self.doc.force(group);
        }
        self.doc.close();
        true
    }

    fn chain_groups(&mut self, chain: &Chain, group: Id, has_function: bool) {
        for index in chain.head.clone() {
            self.link(&chain.links, index);
        }
        let mut is_forced = self.doc.take_inner_break(group);
        self.doc.indent(When::BROKEN);
        for (position, links) in chain.tail.iter().enumerate() {
            let previous = self.get(chain.links[links.start - 1]);
            let link = self.get(chain.links[links.start]);
            self.trailing(previous.end, self.link_start(&link));
            self.doc.line(false, When::group(group, BROKEN));
            if self.is_blank_before_dot(previous.end, self.link_start(&link)) {
                self.doc.line(false, When::group(group, BROKEN));
            }
            if self.has_comment_before(self.link_start(&link)) {
                self.leading_on_own_line(self.link_start(&link));
            }
            for index in links.clone() {
                self.link(&chain.links, index);
            }
            let breaks = self.doc.take_inner_break(group);
            let is_last = position + 1 == chain.tail.len();
            is_forced |= breaks && (!is_last || has_function);
            if breaks && is_last {
                self.doc.mark_inner_break(group);
            }
        }
        self.doc.dedent(When::BROKEN);
        if is_forced {
            self.doc.force(group);
        }
    }

    /// Whether the source has an empty line before the `.` or the comment after `from`.
    fn is_blank_before_dot(&self, from: u32, name: u32) -> bool {
        let gap = self.slice(from, self.next_position(name));
        let spaces = gap.iter().take_while(|byte| byte.is_ascii_whitespace());
        spaces.filter(|&&byte| byte == b'\n').count() > 1
    }

    /// Where a member's name or an index starts.
    fn link_start(&self, link: &Node) -> u32 {
        self.tree
            .nodes
            .get(link.b as usize)
            .map_or(link.end, |node| node.start)
    }

    fn has_chain_comment(&self, chain: &Chain, first_end: u32) -> bool {
        let mut end = first_end;
        for &id in &chain.links[1..] {
            let link = self.tree.get(id);
            if link.kind == Kind::Member && self.has_comment_in(end, self.link_start(link)) {
                return true;
            }
            end = link.end;
        }
        false
    }

    /// Whether parentheses must stay around the object of `id`, which ends the chain there.
    fn is_wrapped_object(&self, id: u32, object: u32) -> bool {
        let node = self.tree.get(object);
        self.tree.get(id).has(flag::CUT_CHAIN) || node.kind == Kind::New
    }

    fn split_chain(&self, id: u32) -> Chain {
        let mut links = vec![id];
        let mut at = id;
        loop {
            let object = self.tree.get(at).a;
            let is_link = matches!(
                self.kind(object),
                Some(Kind::Member | Kind::Index | Kind::Call | Kind::NonNull)
            );
            links.push(object);
            if !is_link || self.is_wrapped_object(at, object) {
                break;
            }
            at = object;
        }
        links.reverse();
        let kind = |index: usize| self.kind(links[index]);
        let is_member = |index: usize| matches!(kind(index), Some(Kind::Member | Kind::Index));
        let mut at = 1;
        while at < links.len()
            && (matches!(kind(at), Some(Kind::Call | Kind::NonNull))
                || self.is_literal_index(links[at]))
        {
            at += 1;
        }
        if !(0..at).any(|index| kind(index) == Some(Kind::Call)) {
            while at + 1 < links.len() && is_member(at) && is_member(at + 1) {
                at += 1;
            }
        }
        let mut head = 0..at;
        let mut tail = Vec::new();
        let mut start = at;
        let mut has_call = false;
        for index in at..links.len() {
            if has_call && kind(index) == Some(Kind::Member) {
                tail.push(start..index);
                start = index;
                has_call = false;
            }
            has_call |= kind(index) == Some(Kind::Call);
        }
        if start < links.len() {
            tail.push(start..links.len());
        }
        if self.joins_head(&links, &head, &tail) {
            head.end = tail.remove(0).end;
        }
        Chain { links, head, tail }
    }

    fn is_literal_index(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        node.kind == Kind::Index && matches!(self.kind(node.b), Some(Kind::Number | Kind::String))
    }

    /// Whether the first call stays next to a short or a capitalized name.
    fn joins_head(&self, links: &[u32], head: &Range<usize>, tail: &[Range<usize>]) -> bool {
        let Some(first) = tail.first() else {
            return false;
        };
        let has_index = self.is(links[first.start], Kind::Index);
        if head.len() == 1 {
            let node = self.tree.get(links[0]);
            if node.kind != Kind::Name {
                return false;
            }
            let name = self.text_of(links[0]);
            let is_statement = self.parent_kind() == Some(Kind::ExpressionStatement);
            return name == b"this"
                || is_factory(name)
                || is_statement && name.len() <= LONGEST_SHORT_NAME
                || has_index;
        }
        let last = self.tree.get(links[head.end - 1]);
        last.kind == Kind::Member && (is_factory(self.text_of(last.b)) || has_index)
    }

    fn link(&mut self, links: &[u32], index: usize) {
        let id = links[index];
        if index == 0 {
            self.path.push(links[1]);
            self.node(id);
            self.path.pop();
            return;
        }
        let node = self.get(id);
        let is_whole = self.path.last() == Some(&id);
        if !is_whole {
            self.path.push(id);
        }
        let next = links.get(index + 1).map(|&next| self.get(next));
        if next.is_some_and(|next| self.is_curried(&node, &next)) {
            self.curried_tail(&node);
        } else {
            self.link_tail(&node);
        }
        if !is_whole {
            self.path.pop();
        }
    }

    /// Writes what a member, index, call or `!` adds to the expression before it.
    pub(super) fn link_tail(&mut self, node: &Node) {
        let is_optional = node.has(flag::OPTIONAL);
        match node.kind {
            Kind::Member => {
                self.trailing(self.get(node.a).end, self.get(node.b).start);
                self.word(if is_optional { "?." } else { "." });
                self.node(node.b);
            }
            Kind::Index => {
                self.word(if is_optional { "?.[" } else { "[" });
                if self.is(node.b, Kind::Number) {
                    self.node(node.b);
                } else {
                    self.group(Group::Fits, |w| {
                        w.bracketed(When::ALWAYS, |w| w.node(node.b));
                    });
                }
                self.word("]");
            }
            Kind::Call => self.call_tail(node),
            Kind::NonNull => self.word("!"),
            Kind::Tagged => {
                self.node(node.b);
                self.node(node.c);
            }
            Kind::Instantiation => self.node(node.b),
            _ => {}
        }
    }
}

/// Whether a name looks like a class or a library, such as `Object`, `$` or `_`.
fn is_factory(name: &[u8]) -> bool {
    name[0].is_ascii_uppercase() || name.iter().all(|byte| matches!(byte, b'$' | b'_'))
}
