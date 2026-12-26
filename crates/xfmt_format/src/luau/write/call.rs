use std::ops::Range;

use super::{GroupId, INDENT, Id, Kind, Node, Writer};
use crate::typescript::{BROKEN, Group, When};

impl Writer<'_> {
    /// Writes a name or an expression in parentheses with the members and calls after it.
    pub(super) fn chain(&mut self, id: Id) {
        let children = self.tree.children(id);
        let links = &children[1..];
        let mut starts: Vec<usize> = (0..links.len())
            .filter(|&at| self.starts_line_of_chain(links, at))
            .collect();
        if starts
            .first()
            .is_some_and(|&first| self.joins_start(children[0], links, first))
        {
            starts.remove(0);
        }
        let first = starts.first().copied().unwrap_or(links.len());
        let has_comment = starts
            .iter()
            .any(|&at| self.has_comment_before_link(links[at]));
        if starts.len() < 2 && !has_comment {
            self.expression(children[0]);
            for &link in links {
                self.link(link);
            }
            return;
        }
        let group = self.doc.open(Group::Chain);
        self.expression(children[0]);
        for &link in &links[..first] {
            self.link(link);
        }
        let does_start_break = self.doc.take_inner_break(group);
        let mut is_forced = has_comment;
        self.indented(When::BROKEN, |w| {
            for (index, &start) in starts.iter().enumerate() {
                let end = starts.get(index + 1).copied().unwrap_or(links.len());
                w.line(false, When::group(group, BROKEN));
                w.links(links, start..end);
                let does_break = w.doc.take_inner_break(group);
                if end < links.len() || does_start_break {
                    is_forced |= does_break;
                } else if does_break {
                    w.doc.mark_inner_break(group);
                }
            }
        });
        if is_forced {
            self.doc.force(group);
        } else if does_start_break {
            self.doc.mark_inner_break(group);
        }
        self.doc.close();
    }

    /// Whether the first call stays next to a name such as `game`, `Players` or `string`.
    fn joins_start(&self, id: Id, links: &[Id], first: usize) -> bool {
        let text = self.tree.first(id).text(self.source);
        let is_short = first == 0 && (text.len() <= INDENT || text[0].is_ascii_uppercase());
        self.is(id, Node::Name)
            && (is_short || self.is(links[first], Node::Member))
            && links[..first]
                .iter()
                .all(|&link| self.is(link, Node::Member))
    }

    fn links(&mut self, links: &[Id], range: Range<usize>) {
        for &link in &links[range] {
            self.link(link);
        }
    }

    /// Whether a link is a method, or a member that is called.
    fn starts_line_of_chain(&self, links: &[Id], at: usize) -> bool {
        match self.tree.kind(links[at]) {
            Node::Method => true,
            Node::Member => links
                .get(at + 1)
                .is_some_and(|&next| self.is(next, Node::Call)),
            _ => false,
        }
    }

    fn has_comment_before_link(&self, link: Id) -> bool {
        let first = self.tree.tokens_of(link).start as usize;
        let before = self.tree.tokens[first - 1];
        self.has_comment_in(before.end, self.tree.tokens[first].start)
    }

    fn link(&mut self, id: Id) {
        let children = self.tree.children(id);
        match self.tree.kind(id) {
            Node::Index => {
                self.next();
                self.key(children[0]);
                self.next();
            }
            Node::Call => self.arguments(children[0]),
            Node::Method => {
                self.next();
                self.next();
                for &child in children {
                    if self.is(child, Node::Instantiation) {
                        self.instantiation(child);
                    } else {
                        self.arguments(child);
                    }
                }
            }
            Node::Instantiation => self.instantiation(id),
            _ => self.until(self.tree.tokens_of(id).end),
        }
    }

    fn instantiation(&mut self, id: Id) {
        self.next();
        self.type_arguments(self.tree.children(id)[0]);
        self.next();
    }

    /// Writes an expression between `[` and `]`, which mustn't touch the brackets of a long text.
    pub(super) fn key(&mut self, id: Id) {
        let is_long = self.peek() == Kind::LongString;
        if is_long {
            self.space();
        }
        if matches!(self.tree.kind(id), Node::Literal | Node::Name) {
            self.expression(id);
        } else {
            self.doc.unlimited();
            self.group(Group::Whole, |w| w.expression(id));
            self.doc.limited();
        }
        if is_long {
            self.space();
        }
    }

    fn arguments(&mut self, id: Id) {
        if self.peek() != Kind::LeftParen {
            self.word("(");
            self.is_spaced = true;
            self.plain_arguments(id);
            return self.word(")");
        }
        let items = self.tree.children(id);
        let close = self.tree.last(id).start;
        match *items {
            [] => return self.empty_brackets(close),
            _ if self.has_breaking_comment(id) => {}
            [only] if self.can_hug(only) || self.hugs_alone(only) => {
                return self.group(Group::Fits, |w| {
                    w.next();
                    w.expression(only);
                    w.next();
                });
            }
            [only] if self.hugs && self.is_plain_call(only) => return self.wrapped_call(only),
            _ => {
                let targets = self.targets(items);
                if !targets.is_empty() {
                    return self.hugging_arguments(items, &targets, close);
                }
            }
        }
        self.group(Group::Fits, |w| {
            w.next();
            w.bracketed(false, close, |w| w.list(items, Self::expression));
            w.next();
        });
    }

    /// Whether an expression that isn't a table or a function shares its brackets with the call that
    /// it is the only argument of, as in `assert(not pcall(function() ... end))`.
    fn hugs_alone(&self, id: Id) -> bool {
        match self.tree.kind(id) {
            Node::Chain => self.holds_lines(id),
            Node::Unary => self.hugs_alone(self.tree.children(id)[0]),
            Node::Binary => match *self.tree.children(id) {
                [first, second] => {
                    self.hugs_alone(first) && matches!(self.tree.kind(second), Node::Literal)
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// Writes arguments without parentheses, or on one line.
    pub(super) fn plain_arguments(&mut self, id: Id) {
        if self.peek() == Kind::LeftParen {
            return self.arguments(id);
        }
        self.expression(self.tree.children(id)[0]);
    }

    /// The arguments that can share their brackets with those of the call: tables and functions at
    /// the end, or the only function.
    fn targets(&self, items: &[Id]) -> Range<usize> {
        let is_target = |item| self.is_multiline(item) || self.hugs && self.can_hug(item);
        let others = items.iter().rposition(|&item| !is_target(item));
        let first = others.map_or(0, |at| at + 1);
        if first < items.len() {
            return first..items.len();
        }
        let mut functions = (0..items.len()).filter(|&at| self.is_multiline(items[at]));
        match (functions.next(), functions.next()) {
            (Some(only), None)
                if self.is(items[only], Node::Closure)
                    || items[only + 1..].iter().all(|&item| self.is_short(item)) =>
            {
                only..only + 1
            }
            _ => 0..0,
        }
    }

    /// Whether an argument can follow a table on the same line.
    fn is_short(&self, id: Id) -> bool {
        matches!(
            self.tree.kind(id),
            Node::Name | Node::Literal | Node::Vararg
        ) || self.is(id, Node::Chain)
            && self.tree.children(id)[1..]
                .iter()
                .all(|&link| self.is(link, Node::Member))
    }

    fn hugging_arguments(&mut self, items: &[Id], targets: &Range<usize>, close: u32) {
        let group = self.doc.open(Group::Hugging);
        self.next();
        self.bracketed(false, close, |w| {
            let mut index = 0;
            w.list(items, |w, item| {
                w.hugged(group, item, targets.contains(&index));
                index += 1;
            });
        });
        self.next();
        self.doc.close();
    }

    /// Writes an item of a group that hugs. A target is one of those that break then.
    pub(super) fn hugged(&mut self, group: GroupId, id: Id, is_target: bool) {
        let kind = if is_target {
            Group::Target
        } else {
            Group::FlatInHug(group)
        };
        self.group(kind, |w| w.expression(id));
    }

    /// Whether this is a call such as `a.b(c)`, whose arguments can break right after both
    /// brackets.
    fn is_plain_call(&self, id: Id) -> bool {
        if !self.is(id, Node::Chain) {
            return false;
        }
        let children = self.tree.children(id);
        let last = children.len() - 1;
        let are_members = children[1..last]
            .iter()
            .all(|&link| self.is(link, Node::Member));
        let takes_arguments = matches!(self.tree.kind(children[last]), Node::Call | Node::Method)
            && !self
                .tree
                .children(self.last_child(children[last]))
                .is_empty();
        self.is(children[0], Node::Name) && are_members && takes_arguments
    }

    fn wrapped_call(&mut self, id: Id) {
        let group = self.doc.open(Group::Wrapper);
        let when = When::group(group, BROKEN);
        self.next();
        self.indented(when, |w| {
            w.line(false, when);
            w.expression(id);
        });
        self.line(false, when);
        self.next();
        self.doc.close();
    }
}
