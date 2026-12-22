use super::{
    node::{Kind, NONE, Node, Tree, flag},
    token::{Comment, Kind as Token},
    write::normalize_number,
};
use crate::Unformattable;

/// A file after parsing.
#[derive(Clone, Copy)]
pub(crate) struct Parsed<'a> {
    pub(crate) source: &'a [u8],
    pub(crate) tree: &'a Tree,
    pub(crate) comments: &'a [Comment],
    pub(crate) first: u32,
}

impl<'a> Parsed<'a> {
    fn text(&self, node: &Node) -> &'a [u8] {
        &self.source[node.start as usize..node.end as usize]
    }

    fn comment(&self, comment: Comment) -> &'a [u8] {
        self.source[comment.start as usize..comment.end as usize].trim_ascii_end()
    }

    /// Where the statement or its first comment starts.
    pub(crate) fn start(&self) -> usize {
        let comment = self.comments.first().map_or(NONE, |comment| comment.start);
        let node = self.tree.nodes.get(self.first as usize);
        node.map_or(comment, |node| node.start.min(comment)) as usize
    }

    /// Whether the statement and its comments fill `text`, which starts at `start` in the source.
    pub(crate) fn is_exactly(&self, start: u32, text: &[u8]) -> bool {
        let comment = self.comments.last().map_or(0, |comment| comment.end);
        let end = self.tree.get(self.first).end.max(comment);
        let filled = &self.source[start as usize..end.max(start) as usize];
        filled.trim_ascii_end() == text
    }

    /// The code next to a comment, or a line break where that comes first.
    fn surroundings(&self, comment: Comment) -> (Option<&u8>, Option<&u8>) {
        let is_code = |byte: &&u8| !matches!(byte, b' ' | b'\t');
        let before = self.source[..comment.start as usize].iter().rfind(is_code);
        let after = self.source[comment.end as usize..].iter().find(is_code);
        (before.or(Some(&b'\n')), after.or(Some(&b'\n')))
    }
}

/// What a comparison keeps between statements.
#[derive(Debug, Default)]
pub(crate) struct Work {
    pairs: Vec<(u32, u32)>,
    is_settled: bool,
}

/// Checks that one statement of the output means the same as in the source and has the same
/// comments. Returns whether everything else that layout depends on is the same as well.
pub(crate) fn verify(
    before: Parsed,
    after: Parsed,
    work: &mut Work,
) -> Result<bool, Unformattable> {
    let lost = first_changed_comment(before, after);
    if let Some(offset) = lost {
        return Err(Unformattable {
            offset,
            reason: "formatting would lose or move a comment",
        });
    }
    work.pairs.clear();
    work.is_settled = true;
    let (old, new) = (before.tree.get(before.first), after.tree.get(after.first));
    let is_same = if before.first == NONE {
        after.first == NONE
    } else {
        after.first != NONE && new.next == NONE && is_same_node(before, after, old, new, work)
    };
    let mut changed = (!is_same).then_some(old.start);
    while changed.is_none()
        && let Some((left, right)) = work.pairs.pop()
    {
        changed = compare_lists(before, after, left, right, work).err();
    }
    if let Some(offset) = changed {
        return Err(Unformattable {
            offset: offset as usize,
            reason: "formatting would change what this code means",
        });
    }
    let mut comments = before.comments.iter().zip(after.comments);
    Ok(work.is_settled
        && comments.all(|(&old, &new)| before.surroundings(old) == after.surroundings(new)))
}

fn first_changed_comment(before: Parsed, after: Parsed) -> Option<usize> {
    let mut formatted = after.comments.iter();
    for &comment in before.comments {
        let is_same = formatted
            .next()
            .is_some_and(|&other| is_same_comment(before.comment(comment), after.comment(other)));
        if !is_same {
            return Some(comment.start as usize);
        }
    }
    formatted.next().map(|_| 0)
}

fn is_same_comment(before: &[u8], after: &[u8]) -> bool {
    if before == after {
        return true;
    }
    let lines = |text| <[u8]>::split(text, |&byte| byte == b'\n').map(<[u8]>::trim_ascii);
    lines(before).eq(lines(after))
}

fn compare_lists(
    before: Parsed,
    after: Parsed,
    left: u32,
    right: u32,
    work: &mut Work,
) -> Result<(), u32> {
    let (mut left, mut right) = (left, right);
    let mut offset = 0;
    while left != NONE && right != NONE {
        let (old, new) = (before.tree.get(left), after.tree.get(right));
        if !is_same_node(before, after, old, new, work) {
            return Err(old.start);
        }
        offset = old.start;
        (left, right) = (old.next, new.next);
    }
    if left == right { Ok(()) } else { Err(offset) }
}

fn is_same_node(before: Parsed, after: Parsed, old: &Node, new: &Node, work: &mut Work) -> bool {
    let is_shaped = old.kind == new.kind
        && old.op == new.op
        && old.flags & !flag::LAYOUT == new.flags & !flag::LAYOUT;
    if !is_shaped {
        return false;
    }
    work.is_settled &= old.flags == new.flags;
    match old.kind {
        Kind::Name | Kind::Private | Kind::TemplateText => before.text(old) == after.text(new),
        Kind::Regex => is_same_regex(before.text(old), after.text(new)),
        Kind::String => is_same_string(before.text(old), after.text(new)),
        Kind::Number => is_same_number(before.text(old), after.text(new)),
        Kind::Directive => {
            let (old, new) = (before.tree.get(old.a), after.tree.get(new.a));
            let (old, new) = (before.text(old), after.text(new));
            old[1..old.len() - 1] == new[1..new.len() - 1]
        }
        Kind::Binary if old.op.is_logical() => {
            let left = operands(before.tree, old);
            let right = operands(after.tree, new);
            let is_same = left.len() == right.len();
            work.pairs.extend(left.into_iter().zip(right));
            is_same
        }
        Kind::Element => {
            work.pairs
                .extend([(old.a, new.a), (old.b, new.b), (old.c, new.c)]);
            has_same_children(before, after, old, new, work)
        }
        Kind::Property
        | Kind::Method
        | Kind::Field
        | Kind::EnumMember
        | Kind::PropertySignature
        | Kind::MethodSignature
            if !old.has(flag::COMPUTED) =>
        {
            work.pairs
                .extend([(old.b, new.b), (old.c, new.c), (old.e, new.e)]);
            is_same_key(before, after, old.a, new.a)
        }
        _ => {
            work.pairs.extend([
                (old.a, new.a),
                (old.b, new.b),
                (old.c, new.c),
                (old.d, new.d),
                (old.e, new.e),
            ]);
            true
        }
    }
}

/// The operands of a chain of one logical operator, however it is grouped.
fn operands(tree: &Tree, node: &Node) -> Vec<u32> {
    let mut found = Vec::new();
    let mut open = vec![node.b, node.a];
    while let Some(id) = open.pop() {
        let inner = tree.get(id);
        if inner.kind == Kind::Binary && inner.op == node.op {
            open.extend([inner.b, inner.a]);
        } else {
            found.push(id);
        }
    }
    found
}

fn is_same_key(before: Parsed, after: Parsed, old: u32, new: u32) -> bool {
    let (old, new) = (before.tree.get(old), after.tree.get(new));
    let (left, right) = (before.text(old), after.text(new));
    match (old.kind, new.kind) {
        (Kind::String, Kind::Name | Kind::Number) => &left[1..left.len() - 1] == right,
        (Kind::String, Kind::String) => is_same_string(left, right),
        (Kind::Number, Kind::Number) => is_same_number(left, right),
        (left_kind, right_kind) => left_kind == right_kind && left == right,
    }
}

/// The order of a regular expression's flags has no meaning.
fn is_same_regex(before: &[u8], after: &[u8]) -> bool {
    let split = |text: &[u8]| {
        let flags = memchr::memrchr(b'/', text).map_or(text.len(), |slash| slash + 1);
        let mut sorted = text[flags..].to_vec();
        sorted.sort_unstable();
        (text[..flags].to_vec(), sorted)
    };
    before == after || split(before) == split(after)
}

fn is_same_number(before: &[u8], after: &[u8]) -> bool {
    let mut normal = Vec::with_capacity(before.len());
    normalize_number(before, &mut normal);
    before == after || normal == after
}

fn is_same_string(before: &[u8], after: &[u8]) -> bool {
    before == after || unquoted(before).eq(unquoted(after))
}

/// The bytes of a string, with escaped quotes read as plain ones.
fn unquoted(text: &[u8]) -> impl Iterator<Item = u8> {
    let content = &text[1..text.len() - 1];
    let mut at = 0;
    let mut escaped = None;
    std::iter::from_fn(move || {
        if let Some(byte) = escaped.take() {
            return Some(byte);
        }
        let &byte = content.get(at)?;
        at += 1;
        if byte != b'\\' {
            return Some(byte);
        }
        let &next = content.get(at)?;
        at += 1;
        if matches!(next, b'"' | b'\'') {
            return Some(next);
        }
        escaped = Some(next);
        Some(byte)
    })
}

/// Compares what an element renders: text with its spaces collapsed, and the other children.
fn has_same_children(
    before: Parsed,
    after: Parsed,
    old: &Node,
    new: &Node,
    work: &mut Work,
) -> bool {
    let (mut left, mut right) = (old.d, new.d);
    let (mut old_text, mut new_text) = (Vec::new(), Vec::new());
    loop {
        left = read_text(before, left, &mut old_text);
        right = read_text(after, right, &mut new_text);
        if old_text != new_text {
            return false;
        }
        if left == NONE || right == NONE {
            return left == right;
        }
        let (old, new) = (before.tree.get(left), after.tree.get(right));
        if !is_same_node(before, after, old, new, work) {
            return false;
        }
        (left, right) = (old.next, new.next);
    }
}

/// Reads the text from a child on, and returns the first child that is not text.
fn read_text(parsed: Parsed, first: u32, text: &mut Vec<u8>) -> u32 {
    text.clear();
    let mut at = first;
    while at != NONE {
        let node = parsed.tree.get(at);
        if node.kind != Kind::JsxText {
            break;
        }
        if node.op == Token::String {
            push_collapsed(b" ", text);
        } else {
            read_lines(parsed.text(node), text);
        }
        at = node.next;
    }
    at
}

fn read_lines(raw: &[u8], text: &mut Vec<u8>) {
    let is_space = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\r');
    let count = memchr::memchr_iter(b'\n', raw).count();
    let mut has_content = false;
    for (index, line) in raw.split(|&byte| byte == b'\n').enumerate() {
        let start = if index == 0 {
            0
        } else {
            line.iter().take_while(|byte| is_space(byte)).count()
        };
        let trailing = if index == count {
            0
        } else {
            line.iter().rev().take_while(|byte| is_space(byte)).count()
        };
        if start + trailing >= line.len() {
            continue;
        }
        if has_content {
            push_collapsed(b" ", text);
        }
        push_collapsed(&line[start..line.len() - trailing], text);
        has_content = true;
    }
}

fn push_collapsed(piece: &[u8], text: &mut Vec<u8>) {
    for &byte in piece {
        let is_space = matches!(byte, b' ' | b'\t' | b'\r');
        if !is_space {
            text.push(byte);
        } else if text.last() != Some(&b' ') {
            text.push(b' ');
        }
    }
}
