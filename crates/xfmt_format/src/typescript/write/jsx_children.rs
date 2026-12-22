use memchr::memchr_iter;

use super::{
    super::{
        layout::{BROKEN, Group, Id, When},
        node::{Kind, NONE, Node, flag},
        token::Kind as Token,
    },
    Writer,
};

const SPACE: &str = "{\" \"}";

/// A piece of an element's children. Contents and separators alternate, starting with content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Nothing,
    Text(u32, u32),
    Child(u32),
    /// A space that must be written as `{" "}` at the end of a line.
    Space,
    Soft,
    Line,
    Hard,
}

impl Part {
    fn is_break(self) -> bool {
        matches!(self, Self::Soft | Self::Hard)
    }

    fn is_trimmed(self) -> bool {
        matches!(self, Self::Nothing | Self::Soft | Self::Hard | Self::Line)
    }
}

impl Writer<'_> {
    pub(super) fn element_with_children(&mut self, node: &Node) {
        let mut parts = Vec::new();
        self.collect_parts(node.d, &mut parts);
        let has_text = self
            .tree
            .list(node.d)
            .any(|child| self.is_meaningful_text(child));
        let parts = simplify(&parts, has_text);
        let children = self.tree.list(node.d);
        let expressions = children
            .clone()
            .filter(|&child| self.is(child, Kind::JsxExpression))
            .count();
        let has_element = children.clone().any(|child| self.is(child, Kind::Element));
        let has_attributes = node.c != NONE && self.get(node.c).next != NONE;
        let is_broken =
            has_element || has_attributes || expressions > 1 || parts.contains(&Part::Hard);
        let group = if is_broken {
            Group::Broken
        } else {
            Group::Fits
        };
        let id = self.doc.open(group);
        self.opening(node);
        self.doc.indent(When::ALWAYS);
        self.doc.line(false, When::ALWAYS);
        if has_text {
            self.doc.open(Group::Fill);
            self.filled(&parts, id);
            self.doc.close();
        } else {
            for part in parts {
                self.stacked(part);
            }
        }
        self.doc.dedent(When::ALWAYS);
        self.doc.line(false, When::ALWAYS);
        self.closing_tag(node);
        self.doc.close();
    }

    fn stacked(&mut self, part: Part) {
        match part {
            Part::Child(id) => self.node(id),
            Part::Text(start, end) => self.doc.text(self.source, start, end),
            Part::Space => self.word(SPACE),
            Part::Soft => self.doc.line(false, When::ALWAYS),
            Part::Line => self.doc.line(true, When::ALWAYS),
            Part::Hard => self.doc.hard_line(false),
            Part::Nothing => {}
        }
    }

    fn filled(&mut self, parts: &[Part], outer: Id) {
        let last = parts.len() - 1;
        for (index, &part) in parts.iter().enumerate() {
            if index % 2 == 0 {
                self.group(Group::Item, |w| w.stacked(part));
                continue;
            }
            let after = |offset: usize| parts.get(index + offset).copied();
            let ends_line = after(1) == Some(Part::Nothing) && after(2) == Some(Part::Hard);
            let is_leading = index == 1 && parts[0] == Part::Nothing;
            if part == Part::Space && (is_leading || index == last || ends_line) {
                self.doc.word_when(SPACE, When::group(outer, BROKEN));
                self.doc
                    .word_when(" ", When::group(outer, super::super::layout::FLAT));
                if is_leading && index != last {
                    self.doc.line(false, When::group(outer, BROKEN));
                }
                continue;
            }
            self.group(Group::Separator, |w| match part {
                Part::Space => {
                    w.doc.word_when(SPACE, When::BROKEN);
                    w.doc.word_when(" ", When::FLAT);
                    w.doc.line(false, When::ALWAYS);
                }
                part => w.stacked(part),
            });
        }
    }

    fn is_meaningful_text(&self, id: u32) -> bool {
        let node = self.tree.get(id);
        if node.kind != Kind::JsxText {
            return false;
        }
        let text = self.jsx_text(node);
        !text.contains(&b'\n') || text.iter().any(|&byte| !is_space(byte))
    }

    /// The text of a child. A `{" "}` is a space.
    fn jsx_text(&self, node: &Node) -> &[u8] {
        if node.op == Token::String {
            b" "
        } else {
            self.slice(node.start, node.end)
        }
    }

    fn collect_parts(&self, first: u32, parts: &mut Vec<Part>) {
        for id in self.tree.list(first) {
            let node = self.tree.get(id);
            if node.kind == Kind::JsxText {
                self.collect_text(node, parts);
                continue;
            }
            parts.push(Part::Child(id));
            let is_before_text = node.next != NONE && self.is_meaningful_text(node.next);
            if is_before_text {
                let next = self.tree.get(node.next);
                let text = self.jsx_text(next);
                let word = text
                    .split(|&byte| is_space(byte))
                    .find(|word| !word.is_empty())
                    .map_or(0, <[u8]>::len);
                parts.push(self.tight_separator(word, node, next));
            } else {
                parts.push(Part::Hard);
            }
        }
    }

    fn collect_text(&self, node: &Node, parts: &mut Vec<Part>) {
        let text = self.jsx_text(node);
        let newlines = memchr_iter(b'\n', text).count();
        let first = text.iter().position(|&byte| !is_space(byte));
        let Some(first) = first else {
            if newlines == 0 {
                parts.extend([Part::Nothing, Part::Space]);
            } else if newlines > 1 {
                parts.extend([Part::Nothing, Part::Hard]);
            }
            return;
        };
        let last = text
            .iter()
            .rposition(|&byte| !is_space(byte))
            .map_or(0, |at| at + 1);
        let words = || {
            text[first..last]
                .split(|&byte| is_space(byte))
                .filter(|word| !word.is_empty())
        };
        let next = self.tree.nodes.get(node.next as usize).unwrap_or(node);
        if first > 0 {
            let has_newline = text[..first].contains(&b'\n');
            let length = words().next().map_or(0, <[u8]>::len);
            parts.push(Part::Nothing);
            parts.push(if has_newline {
                let stays_apart = length == last - first && is_self_closing(next);
                spaced_separator(length, newlines > 0 && !stays_apart)
            } else {
                Part::Space
            });
        }
        let mut at = first;
        while at < last {
            let length = text[at..last]
                .iter()
                .position(|&byte| is_space(byte))
                .unwrap_or(last - at);
            let start = node.start + at as u32;
            if at > first {
                parts.push(Part::Line);
            }
            parts.push(Part::Text(start, start + length as u32));
            at += length;
            at += text[at..last]
                .iter()
                .position(|&byte| !is_space(byte))
                .unwrap_or(0);
        }
        let length = words().next_back().map_or(0, <[u8]>::len);
        if last == text.len() {
            parts.push(self.tight_separator(length, node, next));
        } else if text[last..].contains(&b'\n') {
            let stays_apart = is_self_closing(next);
            parts.push(spaced_separator(length, newlines > 0 && !stays_apart));
        } else {
            parts.push(Part::Space);
        }
    }

    /// What goes between a word and an element that touch.
    fn tight_separator(&self, length: usize, node: &Node, next: &Node) -> Part {
        if (is_self_closing(node) || is_self_closing(next)) && length != 1 {
            Part::Hard
        } else {
            Part::Soft
        }
    }
}

fn is_self_closing(node: &Node) -> bool {
    node.kind == Kind::Element && node.has(flag::SELF_CLOSING)
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\n' | b'\r' | b'\t')
}

fn spaced_separator(length: usize, has_newline: bool) -> Part {
    if length == 1 && has_newline {
        Part::Soft
    } else {
        Part::Hard
    }
}

/// Removes empty pieces and doubled breaks, and the breaks at both ends.
fn simplify(parts: &[Part], has_text: bool) -> Vec<Part> {
    let mut kept: Vec<Part> = Vec::with_capacity(parts.len());
    for &part in parts.iter().rev() {
        kept.push(part);
        while let [.., third, second, first] = kept[..] {
            let is_gap = second == Part::Nothing;
            let is_pair_of_hard = first == Part::Hard && is_gap && third == Part::Hard && has_text;
            let is_line_before_space = first.is_break() && is_gap && third == Part::Space;
            let is_double_space = first == Part::Space && is_gap && third == Part::Space;
            let is_space_before_line = first == Part::Space && is_gap && third.is_break();
            let is_mixed = first.is_break() && is_gap && third.is_break() && first != third;
            let length = kept.len();
            let is_hard_last = is_mixed && third == Part::Hard;
            if is_pair_of_hard || is_line_before_space || is_double_space || is_hard_last {
                kept.truncate(length - 2);
            } else if is_space_before_line || is_mixed {
                kept.drain(length - 3..length - 1);
            } else {
                break;
            }
        }
        if let [.., Part::Nothing, Part::Nothing] = kept[..] {
            kept.truncate(kept.len() - 2);
        }
    }
    kept.reverse();
    while kept.last().is_some_and(|part| part.is_trimmed()) {
        kept.pop();
    }
    let leading = kept
        .chunks(2)
        .take_while(|pair| pair.iter().all(|part| part.is_trimmed()))
        .count();
    kept.drain(..(leading * 2).min(kept.len()));
    kept
}
