use xfmt_layout::Doc;
use xfmt_syntax::{Scanner, Span};

use super::{
    lex::{CLASS, DIGIT, End, Lexer, QUOTE, Unit, WORD},
    node::{Shape, Tree},
    plan,
    token::{Comment, Kind, Token},
    value,
    write::settle_head,
};
use crate::Unformattable;

/// Reads a formatted unit back and compares it with the original.
#[derive(Default)]
pub(super) struct Verifier {
    spans: Vec<Span>,
    doc: Doc,
    unit: Option<Unit>,
    tree: Tree,
    before: Vec<u8>,
    after: Vec<u8>,
}

impl Verifier {
    /// Fails unless `text` holds the unit's tokens, structure and comments, and returns whether a
    /// comment moved past a token. `tree` is empty for a unit without expressions.
    pub(super) fn check(
        &mut self,
        scanner: &Scanner,
        source: &[u8],
        unit: &Unit,
        tree: &Tree,
        text: &[u8],
    ) -> Result<bool, Unformattable> {
        let mut formatted = self.unit.take().unwrap_or_else(Unit::new);
        let is_same = self.reads_back(scanner, source, unit, tree, text, &mut formatted);
        let moved = is_same && !anchors(unit).eq(anchors(&formatted));
        self.unit = Some(formatted);
        if is_same {
            Ok(moved)
        } else {
            Err(changed(unit))
        }
    }

    /// Whether the tokens printed as they stand keep their values and stay apart.
    pub(super) fn keeps_tokens(&mut self, source: &[u8], unit: &Unit, doc: &Doc) -> bool {
        let is_word = |byte: &u8| matches!(CLASS[usize::from(*byte)], WORD | DIGIT | QUOTE);
        let mut touches = false;
        unit.tokens.iter().all(|token| {
            let written = doc.bytes(source, token.text());
            let is_apart = token.space || !touches || !written.first().is_some_and(is_word);
            touches = written.last().is_some_and(is_word);
            is_apart && (!token.scratch || self.keeps_value(token.source(source), written, token))
        })
    }

    fn keeps_value(&mut self, old: &[u8], new: &[u8], token: &Token) -> bool {
        match token.kind {
            Kind::Number => value::is_same_number(old, new),
            Kind::String => {
                value::of_strings([old], &mut self.before);
                value::of_strings([new], &mut self.after);
                self.before == self.after
            }
            _ => old == new,
        }
    }

    fn reads_back(
        &mut self,
        scanner: &Scanner,
        source: &[u8],
        unit: &Unit,
        tree: &Tree,
        text: &[u8],
        formatted: &mut Unit,
    ) -> bool {
        self.spans.clear();
        scanner.scan(text, |span| self.spans.push(span));
        self.doc.clear_scratch();
        let mut lexer = Lexer::new(text, &self.spans, 0);
        if !matches!(lexer.next(formatted, &mut self.doc), Ok(true)) {
            return false;
        }
        settle_head(formatted);
        let same_end = (formatted.end == End::Header) == (unit.end == End::Header);
        let is_whole = text[lexer.at.min(text.len())..].trim_ascii().is_empty();
        if !same_end || !is_whole || formatted.head != unit.head {
            return false;
        }
        self.has_same_tokens(source, &unit.tokens, text, &formatted.tokens)
            && has_same_comments(source, &unit.comments, text, &formatted.comments)
            && plan::plan(formatted, &mut self.tree).is_ok()
            && has_same_structure(tree, &self.tree)
    }

    fn has_same_tokens(
        &mut self,
        source: &[u8],
        tokens: &[Token],
        text: &[u8],
        formatted: &[Token],
    ) -> bool {
        let (mut left, mut right) = (0, 0);
        loop {
            left += layout_tokens(&tokens[left..]);
            right += layout_tokens(&formatted[right..]);
            let (Some(old), Some(new)) = (tokens.get(left), formatted.get(right)) else {
                return left == tokens.len() && right == formatted.len();
            };
            if old.kind != new.kind {
                return false;
            }
            let (old_text, new_text) = (old.source(source), new.source(text));
            if old.kind == Kind::String {
                let old_end = left + strings(&tokens[left..]);
                let new_end = right + strings(&formatted[right..]);
                let is_same = old_end - left == 1 && new_end - right == 1 && old_text == new_text;
                if !is_same {
                    let old = tokens[left..old_end]
                        .iter()
                        .map(|token| token.source(source));
                    value::of_strings(old, &mut self.before);
                    let new = formatted[right..new_end]
                        .iter()
                        .map(|token| token.source(text));
                    value::of_strings(new, &mut self.after);
                    if self.before != self.after {
                        return false;
                    }
                }
                (left, right) = (old_end, new_end);
                continue;
            }
            let is_same = old_text == new_text
                || old.kind == Kind::Number && value::is_same_number(old_text, new_text);
            if !is_same {
                return false;
            }
            left += 1;
            right += 1;
        }
    }
}

pub(super) fn changed(unit: &Unit) -> Unformattable {
    Unformattable {
        offset: unit.tokens[0].start as usize,
        reason: "xfmt could not format this statement without changing it",
    }
}

/// Counts the leading tokens that the style may add or drop. What they group is compared
/// through the expression trees.
fn layout_tokens(tokens: &[Token]) -> usize {
    tokens
        .iter()
        .take_while(|token| matches!(token.kind, Kind::OpenParen | Kind::CloseParen | Kind::Comma))
        .count()
}

/// Counts the tokens before each comment, ignoring those that the style may add or drop.
fn anchors(unit: &Unit) -> impl Iterator<Item = usize> + '_ {
    let mut at = 0;
    let mut count = 0;
    unit.comments.iter().map(move |comment| {
        for token in &unit.tokens[at..comment.before as usize] {
            count += usize::from(layout_tokens(std::slice::from_ref(token)) == 0);
        }
        at = comment.before as usize;
        count
    })
}

fn strings(tokens: &[Token]) -> usize {
    tokens
        .iter()
        .take_while(|token| token.kind == Kind::String)
        .count()
}

fn has_same_structure(left: &Tree, right: &Tree) -> bool {
    let shape = |shape: Shape| {
        if shape == Shape::Bare {
            Shape::Tuple
        } else {
            shape
        }
    };
    left.nodes.len() == right.nodes.len()
        && left.nodes.iter().zip(&right.nodes).all(|(left, right)| {
            shape(left.shape) == shape(right.shape)
                && left.detail == right.detail
                && left.child == right.child
                && left.next == right.next
        })
}

fn has_same_comments(source: &[u8], left: &[Comment], text: &[u8], right: &[Comment]) -> bool {
    let words = |source: &[u8], comment: &Comment| {
        let text = &source[comment.start as usize + 1..comment.end as usize];
        let text = text.strip_prefix(b" ").unwrap_or(text);
        text.strip_prefix("\u{a0}".as_bytes())
            .unwrap_or(text)
            .to_vec()
    };
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| words(source, left) == words(text, right))
}
