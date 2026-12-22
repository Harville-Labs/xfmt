use memchr::{memchr, memchr2};

use super::{Kind, Run, Span, is_word};

const MAX_DEPTH: usize = 64;

enum Tag {
    Open,
    Closed,
    Unfinished,
}

impl<V: FnMut(Span)> Run<'_, V> {
    /// Returns the end of the element that starts here, or `None` when `<` is an operator or
    /// opens type parameters.
    pub(super) fn jsx_end(&mut self, start: usize, depth: usize) -> Option<usize> {
        if self.jsx_depth >= MAX_DEPTH || !self.regex_can_start(start) || !self.is_tag(start) {
            return None;
        }
        self.jsx_depth += 1;
        let end = self.element_end(start, depth);
        self.jsx_depth -= 1;
        Some(end)
    }

    fn is_tag(&self, start: usize) -> bool {
        let name = &self.source[start + 1..];
        if name.first() == Some(&b'>') {
            return true;
        }
        let length = name
            .iter()
            .take_while(|&&byte| is_word(byte) || matches!(byte, b'-' | b'.' | b':'))
            .count();
        let after = name[length..].trim_ascii_start();
        let is_parameter = after
            .strip_prefix(b"extends")
            .is_some_and(|rest| rest.first().is_some_and(u8::is_ascii_whitespace));
        length > 0
            && !name[0].is_ascii_digit()
            && !matches!(after.first(), Some(b',' | b'='))
            && !is_parameter
    }

    fn element_end(&mut self, start: usize, depth: usize) -> usize {
        let mut open = 0usize;
        let mut at = start;
        loop {
            if self.byte(at + 1) == Some(b'/') {
                let Some(close) = memchr(b'>', &self.source[at..]) else {
                    return self.source.len();
                };
                at += close + 1;
                open = open.saturating_sub(1);
            } else {
                let (end, tag) = self.tag_end(at + 1, depth);
                at = end;
                match tag {
                    Tag::Open => open += 1,
                    Tag::Closed => {}
                    Tag::Unfinished => return end,
                }
            }
            if open == 0 {
                return at;
            }
            at = self.children_end(at, depth);
            if at >= self.source.len() {
                return at;
            }
        }
    }

    fn tag_end(&mut self, from: usize, depth: usize) -> (usize, Tag) {
        let mut angles = 0usize;
        let mut at = from;
        while let Some(byte) = self.byte(at) {
            match byte {
                b'>' if angles > 0 => angles -= usize::from(self.source[at - 1] != b'='),
                b'>' => return (at + 1, Tag::Open),
                b'<' => angles += 1,
                b'/' if self.at(at, "/>") => return (at + 2, Tag::Closed),
                b'/' if self.at(at, "//") || self.at(at, "/*") => {
                    at = self.step(at, depth);
                    continue;
                }
                b'"' | b'\'' => {
                    let rest = &self.source[at + 1..];
                    let end = memchr(byte, rest).map_or(self.source.len(), |n| at + n + 2);
                    at = self.jsx_string(at, end, depth);
                    continue;
                }
                b'{' => {
                    at = self.interpolation_end(at + 1, depth);
                    continue;
                }
                _ => {}
            }
            at += 1;
        }
        (at, Tag::Unfinished)
    }

    fn children_end(&mut self, from: usize, depth: usize) -> usize {
        let mut at = from;
        loop {
            let rest = &self.source[at..];
            let end = memchr2(b'<', b'{', rest).map_or(self.source.len(), |n| at + n);
            let text = &self.source[at..end];
            let first = text.len() - text.trim_ascii_start().len();
            let length = text.trim_ascii().len();
            self.jsx_string(at + first, at + first + length, depth);
            if self.byte(end) != Some(b'{') {
                return end;
            }
            at = self.interpolation_end(end + 1, depth);
        }
    }

    fn jsx_string(&mut self, start: usize, end: usize, depth: usize) -> usize {
        if depth == 0 {
            self.emit(Kind::String, start, end);
        }
        end
    }
}
