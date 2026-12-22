use memchr::{memchr, memchr2, memmem};
use xfmt_layout::{Breaks, Origin, Text, display_width};

use super::{
    layout::{Layout, Level},
    node::Node,
    strings::{self, Prefix, QuoteCounts},
    token::{TRIPLE, Token},
};

struct Part<'a> {
    kinds: Prefix,
    quote: u8,
    body: &'a [u8],
}

impl<'a> Part<'a> {
    fn of(source: &'a [u8], token: &Token) -> Option<Self> {
        let text = token.source(source);
        let quote = memchr2(b'"', b'\'', text)?;
        Some(Self {
            kinds: Prefix::of(&text[..quote]),
            quote: text[quote],
            body: text.get(quote + 1..text.len() - 1)?,
        })
    }
}

impl Layout<'_> {
    pub(super) fn strings(&mut self, node: Node) {
        if node.first == node.last {
            return self.token(node.first as usize);
        }
        self.comments_before(node.first as usize);
        let opened = self.open_operands();
        self.string_parts(node);
        self.close_if(opened);
    }

    /// Writes adjacent string literals as one when they fit on the line, and otherwise with
    /// one literal per line.
    pub(super) fn string_parts(&mut self, node: Node) {
        self.comments_before(node.first as usize);
        let Some((text, width)) = self.joined(node) else {
            let (first, last) = (
                self.tokens[node.first as usize],
                self.tokens[node.last as usize],
            );
            let between = &self.source[first.end as usize..last.start as usize];
            if !self.is_unbreakable() && memchr(b'\n', between).is_some() {
                self.doc.break_parent();
            }
            return self.separate_strings(node);
        };
        let breaks = match self.level {
            Level::Statement | Level::Inside(_) => return self.doc.text(text, width),
            Level::Optional(group) => Breaks::OnlyInside(group),
            Level::Brackets => Breaks::WithGroup,
        };
        let choice = self.doc.when_flat(breaks);
        self.doc.text(text, width);
        let choice = self.doc.or_when_broken(choice);
        self.separate_strings(node);
        self.doc.end_choice(choice);
    }

    fn separate_strings(&mut self, node: Node) {
        for at in node.first as usize..=node.last as usize {
            if at > node.first as usize {
                self.end_of_line_comments(at);
                self.line(true);
            }
            self.token(at);
        }
    }

    fn joined(&mut self, node: Node) -> Option<(Text, usize)> {
        let (first, last) = (node.first as usize, node.last as usize);
        if self.has_comment_between(first, last) {
            return None;
        }
        let tokens = &self.tokens[first..=last];
        let mut counts = QuoteCounts::default();
        let mut has_fields = false;
        let mut has_names = false;
        for (index, token) in tokens.iter().enumerate() {
            let part = Part::of(self.source, token)?;
            let next = tokens.get(index + 1);
            let next = next.and_then(|next| Part::of(self.source, next));
            if token.has(TRIPLE)
                || part.kinds.raw
                || memchr(b'\n', part.body).is_some()
                || next.is_some_and(|next| extends_octal_escape(part.body, next.body))
            {
                return None;
            }
            has_fields |= part.kinds.fields;
            has_names |= !part.kinds.fields && memmem::find(part.body, b"\\N{").is_some();
            let added = strings::count_quotes(part.body, part.kinds);
            counts.single += added.single;
            counts.double += added.double;
        }
        if has_fields && has_names {
            return None;
        }
        let source = self.source;
        let kinds = Part::of(source, &tokens[0])?.kinds;
        let out = self.doc.scratch();
        let start = out.len();
        let wanted = counts.preferred();
        if has_fields {
            out.push(b'f');
        } else if kinds.bytes {
            out.push(b'b');
        }
        out.push(wanted);
        for token in tokens {
            let part = Part::of(source, token)?;
            let from = out.len();
            if !strings::write_body(part.body, part.quote, wanted, 1, part.kinds, out) {
                out.truncate(start);
                return None;
            }
            if has_fields && !part.kinds.fields {
                double_braces(out, from);
            }
        }
        out.push(wanted);
        let text = Text {
            origin: Origin::Scratch,
            start: start as u32,
            end: out.len() as u32,
        };
        let width = display_width(&out[start..]);
        Some((text, width))
    }
}

fn double_braces(out: &mut Vec<u8>, from: usize) {
    if !out[from..].iter().any(|byte| matches!(byte, b'{' | b'}')) {
        return;
    }
    let text = out.split_off(from);
    for byte in text {
        out.push(byte);
        if matches!(byte, b'{' | b'}') {
            out.push(byte);
        }
    }
}

/// Whether joining would let the second string's first digit continue an octal escape at the
/// end of the first.
fn extends_octal_escape(body: &[u8], next: &[u8]) -> bool {
    let digits = body
        .iter()
        .rev()
        .take_while(|byte| matches!(byte, b'0'..=b'7'))
        .count();
    let before = &body[..body.len() - digits];
    (1..3).contains(&digits)
        && next.first().is_some_and(|byte| matches!(byte, b'0'..=b'7'))
        && before
            .iter()
            .rev()
            .take_while(|&&byte| byte == b'\\')
            .count()
            % 2
            == 1
}
