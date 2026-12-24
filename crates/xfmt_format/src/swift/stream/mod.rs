mod bindings;
mod calls;
mod chains;
mod comments;
mod declarations;
mod expressions;
mod lists;
mod operators;
mod statements;
mod types;

use super::{
    gaps::{Gaps, IGNORE},
    item::{Comment, Item, Verbatim},
    lex::refuse,
    token::{Kind, Piece},
    tree::{Child, Id, NONE, Node, Tree},
};
use crate::Unformattable;

const IS_DROPPED: u8 = 1;
const FOLLOWS_EFFECT: u8 = 2;
const CONTINUES: u8 = 4;

/// What the printer needs to know about a file.
#[derive(Default)]
pub(super) struct Items {
    pub list: Vec<Item>,
    pub comments: Vec<Comment>,
    pub comment_parts: Vec<(u32, u32)>,
    pub verbatims: Vec<Verbatim>,
}

#[derive(Clone, Copy)]
struct Link {
    item: Item,
    next: u32,
}

#[derive(Clone, Copy)]
struct Group {
    start: u32,
    end: u32,
    previous: u32,
}

/// What goes before and after each token, besides comments.
#[derive(Default)]
pub(super) struct Notes {
    before: Vec<Link>,
    before_ends: Vec<(u32, u32)>,
    after: Vec<Item>,
    groups: Vec<Group>,
    last_group: Vec<u32>,
    flags: Vec<u8>,
    /// The node that a closing bracket or comma belongs to.
    closes: Vec<Id>,
    has_breaks: Vec<bool>,
    steps: Vec<Step>,
    pieces: Vec<Piece>,
}

#[derive(Clone, Copy)]
enum Step {
    Visit(Child),
    LeaveContext(bool),
}

/// Turns a tree into what the printer follows, the way swift-format does.
pub(super) struct Stream<'a> {
    source: &'a str,
    tree: &'a Tree,
    gaps: &'a Gaps,
    notes: &'a mut Notes,
    items: &'a mut Items,
    last_break: usize,
    can_join_newlines: bool,
    /// Whether the node is in an `#if` that holds part of a chain of calls.
    is_in_chain_condition: bool,
    /// Whether a call that is the only argument shares the brackets of the call around it.
    hugs: bool,
    refusal: Option<u32>,
}

impl<'a> Stream<'a> {
    pub fn new(
        source: &'a str,
        tree: &'a Tree,
        gaps: &'a Gaps,
        notes: &'a mut Notes,
        items: &'a mut Items,
    ) -> Self {
        let count = tree.tokens.len();
        notes.before.clear();
        notes.after.clear();
        notes.groups.clear();
        notes.steps.clear();
        reset(&mut notes.before_ends, count, (NONE, NONE));
        reset(&mut notes.last_group, count, NONE);
        reset(&mut notes.flags, count, 0);
        reset(&mut notes.closes, count, NONE);
        reset(&mut notes.has_breaks, tree.count(), false);
        items.list.clear();
        items.comments.clear();
        items.comment_parts.clear();
        items.verbatims.clear();
        Self {
            source,
            tree,
            gaps,
            notes,
            items,
            last_break: usize::MAX,
            can_join_newlines: false,
            is_in_chain_condition: false,
            hugs: false,
            refusal: None,
        }
    }

    pub fn hugging(mut self, hugs: bool) -> Self {
        self.hugs = hugs;
        self
    }

    pub fn fill(mut self) -> Result<(), Unformattable> {
        let root = self.tree.count() as Id - 1;
        self.notes.steps.push(Step::Visit(Child::node(root)));
        while let Some(step) = self.notes.steps.pop() {
            match step {
                Step::LeaveContext(outer) => self.is_in_chain_condition = outer,
                Step::Visit(child) => match child.as_node() {
                    None => self.token(child.as_token().unwrap_or(NONE)),
                    Some(node) => self.enter(node),
                },
            }
        }
        match self.refusal {
            Some(token) => refuse(
                self.tree.tokens[token as usize].start as usize,
                "xfmt can't tell how this attribute or string should look",
            ),
            None => Ok(()),
        }
    }

    fn enter(&mut self, node: Id) {
        let kind = self.tree.kind(node);
        let context = match kind {
            Node::Argument => Some(false),
            Node::IfConfigDecl if self.tree.parent_is(node, Node::PostfixIfConfig) => Some(true),
            _ => None,
        };
        if let Some(context) = context {
            let outer = std::mem::replace(&mut self.is_in_chain_condition, context);
            self.notes.steps.push(Step::LeaveContext(outer));
        }
        if self.visit(node, kind) {
            let children = self.tree.children(node);
            self.notes
                .steps
                .extend(children.iter().rev().map(|child| Step::Visit(*child)));
        }
    }

    fn before(&mut self, token: u32, items: &[Item]) {
        if token == NONE {
            return;
        }
        for item in items {
            let link = self.notes.before.len() as u32;
            self.notes.before.push(Link {
                item: *item,
                next: NONE,
            });
            let ends = &mut self.notes.before_ends[token as usize];
            if ends.1 == NONE {
                ends.0 = link;
            } else {
                self.notes.before[ends.1 as usize].next = link;
            }
            ends.1 = link;
        }
    }

    /// Puts items after a token, in front of those that are already there.
    fn after(&mut self, token: u32, items: &[Item]) {
        if token == NONE || items.is_empty() {
            return;
        }
        let start = self.notes.after.len() as u32;
        self.notes.after.extend_from_slice(items);
        let last = &mut self.notes.last_group[token as usize];
        self.notes.groups.push(Group {
            start,
            end: self.notes.after.len() as u32,
            previous: *last,
        });
        *last = self.notes.groups.len() as u32 - 1;
    }

    fn flag(&mut self, token: u32, flag: u8) {
        if let Some(flags) = self.notes.flags.get_mut(token as usize) {
            *flags |= flag;
        }
    }

    fn has_flag(&self, token: u32, flag: u8) -> bool {
        self.notes
            .flags
            .get(token as usize)
            .is_some_and(|flags| flags & flag != 0)
    }

    fn closes(&mut self, token: u32, node: Id) {
        if let Some(owner) = self.notes.closes.get_mut(token as usize) {
            *owner = node;
        }
    }

    fn first(&self, node: Id) -> u32 {
        self.tree.first(node)
    }

    fn last(&self, node: Id) -> u32 {
        self.tree.last(node)
    }

    fn child(&self, node: Id, kind: Node) -> Option<Id> {
        self.tree.child(node, kind)
    }

    /// The first token right below a node, or `NONE`.
    fn keyword(&self, node: Id) -> u32 {
        self.tree.direct_tokens(node).next().unwrap_or(NONE)
    }

    fn punctuation(&self, node: Id, kind: Kind) -> u32 {
        self.tree.token(node, kind)
    }

    fn word(&self, node: Id, word: &str) -> u32 {
        self.tree.word(node, word, self.source)
    }

    fn text(&self, token: u32) -> &'a str {
        self.tree
            .tokens
            .get(token as usize)
            .map_or("", |token| token.text(self.source))
    }

    fn is_ignored(&self, node: Id) -> bool {
        self.gaps.is_ignored(self.source, self.first(node), IGNORE)
    }

    /// Notes what goes around the tokens of a node, and says whether to look inside it.
    fn visit(&mut self, node: Id, kind: Node) -> bool {
        match kind {
            Node::CodeBlockItem | Node::MemberItem if self.is_ignored(node) => {
                self.verbatim(node);
                return false;
            }
            Node::OtherArguments => {
                self.other_arguments(node);
                return false;
            }
            Node::StringLiteral
                if self.tree.has_token(node, Kind::MultilineString) && self.is_ignored(node) =>
            {
                self.verbatim(node);
                self.after_token(self.last(node));
                return false;
            }
            _ => {}
        }
        self.visit_declaration(node, kind);
        true
    }
}

fn reset<T: Clone>(list: &mut Vec<T>, count: usize, value: T) {
    list.clear();
    list.resize(count, value);
}
