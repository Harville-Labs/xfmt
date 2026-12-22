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

/// A chain of members and calls, as places in the writer's `links` and `link_groups`. The first
/// link is what the chain starts from.
#[derive(Debug, Clone)]
struct Chain {
    links: Range<usize>,
    head: Range<usize>,
    tail: Range<usize>,
}

impl Writer<'_> {
    /// Writes a call on a member as a chain. Returns whether it was one.
    pub(super) fn chain(&mut self, id: u32) -> bool {
        let callee = self.get(id).a;
        if !matches!(self.kind(callee), Some(Kind::Member | Kind::Index))
            || self.is_wrapped_object(id, callee)
        {
            return false;
        }
        let chain = self.split_chain(id);
        self.write_chain(id, &chain);
        self.links.truncate(chain.links.start);
        self.link_groups.truncate(chain.tail.start);
        true
    }

    fn write_chain(&mut self, id: u32, chain: &Chain) {
        let end = self.tree.get(id).end;
        let first_end = self.linked(chain.links.start).end;
        let has_comment = self.has_comment_before(end) && self.has_chain_comment(chain, first_end);
        if chain.tail.len() <= 1 && !has_comment {
            self.doc.open(Group::Fits);
            for index in chain.links.clone() {
                self.link(chain, index);
            }
            return self.doc.close();
        }
        let (mut calls, mut has_function, mut is_complex) = (0, false, false);
        for index in chain.links.start + 1..chain.links.end {
            let call = self.linked(index);
            if call.kind != Kind::Call {
                continue;
            }
            calls += 1;
            let is_last = index + 1 == chain.links.end;
            for argument in self.tree.list(self.tree.get(call.c).a) {
                has_function |= !is_last && self.is_function(argument);
                is_complex |= !self.is_simple_argument(argument, 0);
            }
        }
        let group = self.doc.open(Group::Chain);
        self.chain_groups(chain, group, has_function);
        if has_comment || is_complex && calls > MOST_CALLS_ON_A_LINE {
            self.doc.force(group);
        }
        self.doc.close();
    }

    fn linked(&self, index: usize) -> &Node {
        self.tree.get(self.links[index])
    }

    fn chain_groups(&mut self, chain: &Chain, group: Id, has_function: bool) {
        for index in chain.head.clone() {
            self.link(chain, index);
        }
        let mut is_forced = self.doc.take_inner_break(group);
        self.doc.indent(When::BROKEN);
        for position in chain.tail.clone() {
            let links = self.link_groups[position].clone();
            let previous = self.linked(links.start - 1).end;
            let start = self.link_start(self.linked(links.start));
            self.trailing(previous, start);
            self.doc.line(false, When::group(group, BROKEN));
            if self.is_blank_before_dot(previous, start) {
                self.doc.line(false, When::group(group, BROKEN));
            }
            if self.has_comment_before(start) {
                self.leading_on_own_line(start);
            }
            for index in links {
                self.link(chain, index);
            }
            let breaks = self.doc.take_inner_break(group);
            let is_last = position + 1 == chain.tail.end;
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
        for index in chain.links.start + 1..chain.links.end {
            let link = self.linked(index);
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

    fn split_chain(&mut self, id: u32) -> Chain {
        let start = self.links.len();
        self.links.push(id);
        let mut at = id;
        loop {
            let object = self.tree.get(at).a;
            let is_link = matches!(
                self.kind(object),
                Some(Kind::Member | Kind::Index | Kind::Call | Kind::NonNull)
            );
            self.links.push(object);
            if !is_link || self.is_wrapped_object(at, object) {
                break;
            }
            at = object;
        }
        self.links[start..].reverse();
        let links = start..self.links.len();
        let mut head = start..self.end_of_head(&links);
        let first_group = self.link_groups.len();
        let mut group = head.end;
        let mut has_call = false;
        for index in head.end..links.end {
            let kind = self.linked(index).kind;
            if has_call && kind == Kind::Member {
                self.link_groups.push(group..index);
                group = index;
                has_call = false;
            }
            has_call |= kind == Kind::Call;
        }
        if group < links.end {
            self.link_groups.push(group..links.end);
        }
        let mut tail = first_group..self.link_groups.len();
        if !tail.is_empty() && self.joins_head(&head) {
            head.end = self.link_groups[tail.start].end;
            tail.start += 1;
        }
        Chain { links, head, tail }
    }

    /// Where the links that always stay next to the start of a chain end.
    fn end_of_head(&self, links: &Range<usize>) -> usize {
        let is_member =
            |index: usize| matches!(self.linked(index).kind, Kind::Member | Kind::Index);
        let mut at = links.start + 1;
        while at < links.end
            && (matches!(self.linked(at).kind, Kind::Call | Kind::NonNull)
                || self.is_literal_index(self.links[at]))
        {
            at += 1;
        }
        if !(links.start..at).any(|index| self.linked(index).kind == Kind::Call) {
            while at + 1 < links.end && is_member(at) && is_member(at + 1) {
                at += 1;
            }
        }
        at
    }

    fn is_literal_index(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        node.kind == Kind::Index && matches!(self.kind(node.b), Some(Kind::Number | Kind::String))
    }

    /// Whether the first call stays next to a short or a capitalized name.
    fn joins_head(&self, head: &Range<usize>) -> bool {
        let has_index = self.linked(head.end).kind == Kind::Index;
        if head.len() == 1 {
            let first = self.links[head.start];
            if !self.is(first, Kind::Name) {
                return false;
            }
            let name = self.text_of(first);
            let is_statement = self.parent_kind() == Some(Kind::ExpressionStatement);
            return name == b"this"
                || is_factory(name)
                || is_statement && name.len() <= LONGEST_SHORT_NAME
                || has_index;
        }
        let last = self.linked(head.end - 1);
        last.kind == Kind::Member && (is_factory(self.text_of(last.b)) || has_index)
    }

    fn link(&mut self, chain: &Chain, index: usize) {
        let id = self.links[index];
        if index == chain.links.start {
            self.path.push(self.links[index + 1]);
            self.node(id);
            self.path.pop();
            return;
        }
        let node = self.get(id);
        let is_whole = self.path.last() == Some(&id);
        if !is_whole {
            self.path.push(id);
        }
        let is_last = index + 1 == chain.links.end;
        if !is_last && self.is_curried(node, self.linked(index + 1)) {
            self.curried_tail(node);
        } else {
            self.link_tail(node);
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
