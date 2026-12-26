//! Checks that two versions of a file have the same syntax, words and comments.

use super::{
    quotes,
    token::{Kind, Token},
    tree::{Id, Node, Tree},
};
use crate::Unformattable;

pub(super) const FAILED: Unformattable = Unformattable {
    offset: 0,
    reason: "xfmt could not format it without changing what it does. Please report this",
};

#[derive(Clone, Copy)]
pub(super) struct Side<'a> {
    pub source: &'a [u8],
    pub tree: &'a Tree,
}

impl Side<'_> {
    pub(super) fn check(self, after: Self) -> Result<(), Unformattable> {
        let is_same = self.has_same_comments(after) && self.has_same_syntax(after);
        if is_same { Ok(()) } else { Err(FAILED) }
    }

    fn has_same_syntax(self, after: Self) -> bool {
        let mut waiting = vec![(self.tree.root(), after.tree.root())];
        while let Some((first, second)) = waiting.pop() {
            let kind = self.tree.kind(first);
            if kind != after.tree.kind(second) || !self.has_same_words(after, first, second) {
                return false;
            }
            let children = (self.tree.children(first), after.tree.children(second));
            if children.0.len() != children.1.len() {
                return false;
            }
            for (index, (&one, &two)) in children.0.iter().zip(children.1).enumerate() {
                let one = self.settled(first, index, one);
                waiting.push((one, after.settled(second, index, two)));
            }
        }
        true
    }

    /// An expression without the parentheses that don't matter where it stands, and a result likewise.
    fn settled(self, parent: Id, index: usize, id: Id) -> Id {
        let is_result = match self.tree.kind(parent) {
            Node::ReturnType => true,
            Node::FunctionType => index + 1 == self.tree.children(parent).len(),
            _ => false,
        };
        if is_result && self.tree.has_loose_parentheses(id) {
            return self.tree.children(id)[0];
        }
        let is_condition = match self.tree.kind(parent) {
            Node::IfClause | Node::While => index == 0,
            Node::Repeat => index == 1,
            Node::Parenthesized => true,
            _ => false,
        };
        if is_condition {
            self.tree.without_parentheses(id)
        } else {
            id
        }
    }

    fn has_same_words(self, after: Self, first: Id, second: Id) -> bool {
        let kind = self.tree.kind(first);
        let mut second = after.words(kind, second);
        self.words(kind, first).all(|token| {
            second
                .next()
                .is_some_and(|other| is_same(self.source, token, after.source, other))
        }) && second.next().is_none()
    }

    /// The tokens right below a node, without those that the formatter may add or leave out.
    fn words(self, node: Node, id: Id) -> impl Iterator<Item = Token> {
        let tokens = self.tree.direct_tokens(id);
        tokens
            .map(|token| self.tree.tokens[token as usize])
            .filter(move |token| match node {
                Node::Block => token.kind != Kind::Semicolon,
                Node::Table | Node::TypeTable => !token.kind.is_separator(),
                Node::Arguments | Node::Union | Node::Intersection => false,
                _ => true,
            })
    }

    /// Whether the comments are the same, and stand between the same words.
    fn has_same_comments(self, after: Self) -> bool {
        if self.tree.comments.len() != after.tree.comments.len() {
            return false;
        }
        let mut places = (Places::new(self), Places::new(after));
        let mut comments = self.tree.comments.iter().zip(&after.tree.comments);
        comments.all(|(first, second)| {
            let texts = (first.text(self.source), second.text(after.source));
            texts.0.trim_ascii_end() == texts.1.trim_ascii_end()
                && places.0.words_before(first.start) == places.1.words_before(second.start)
        })
    }
}

/// Counts the tokens before each comment, but not those that may come or go.
struct Places<'a> {
    side: Side<'a>,
    token: usize,
    count: usize,
}

impl<'a> Places<'a> {
    fn new(side: Side<'a>) -> Self {
        Self {
            side,
            token: 0,
            count: 0,
        }
    }

    fn words_before(&mut self, position: u32) -> usize {
        while let Some(token) = self.side.tree.tokens.get(self.token)
            && token.start < position
        {
            let is_loose = matches!(
                token.kind,
                Kind::Comma
                    | Kind::Semicolon
                    | Kind::LeftParen
                    | Kind::RightParen
                    | Kind::Pipe
                    | Kind::Ampersand
            ) || token.kind.joins_operands();
            self.count += usize::from(!is_loose);
            self.token += 1;
        }
        self.count
    }
}

fn is_same(source: &[u8], first: Token, other: &[u8], second: Token) -> bool {
    if first.kind != second.kind {
        return false;
    }
    let texts = (first.text(source), second.text(other));
    texts.0 == texts.1
        || match first.kind {
            Kind::String => quotes::is_same(texts.0, texts.1),
            Kind::Number => {
                let is_short = |text: &[u8]| text.first() == Some(&b'.');
                is_short(texts.0) && texts.1.strip_prefix(b"0") == Some(texts.0)
            }
            _ => false,
        }
}
