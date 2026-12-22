use std::ops::Range;

use crate::code::{Code, word};

use super::{Language, Scan};

/// One stretch of a text that the code builds, as places in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Piece {
    Text(Range<usize>),
    Value(Range<usize>),
}

/// Methods that return the text they are called on with only its edges or type changed.
const SAME_TEXT: &[&[u8]] = &[
    b"strip",
    b"rstrip",
    b"lstrip",
    b"encode",
    b"trim",
    b"trimStart",
    b"trimEnd",
    b"as_str",
    b"to_string",
    b"to_owned",
    b"into",
    b"as_ref",
];

const LONGEST_NAME: usize = 256;

impl Scan<'_> {
    /// Reads an expression as text with values between it, or nothing when it is anything else.
    pub(super) fn pieces(&self, tokens: Range<usize>) -> Option<Vec<Piece>> {
        let mut tokens = tokens;
        while self.language == Language::Rust && self.code(tokens.start).is(b'&') {
            tokens.start += 1;
        }
        while tokens.len() > 2
            && self.code(tokens.start).is(b'(')
            && self.close_of(tokens.start) == Some(tokens.end - 1)
        {
            tokens = tokens.start + 1..tokens.end - 1;
        }
        let mut pieces = Vec::new();
        let mut at = tokens.start;
        while at < tokens.end {
            let end = self.operand_end(at, tokens.end)?;
            self.operand(at..end, &mut pieces)?;
            at = end + 1;
        }
        let has_text = pieces.iter().any(|piece| matches!(piece, Piece::Text(_)));
        has_text.then_some(pieces)
    }

    fn operand_end(&self, from: usize, end: usize) -> Option<usize> {
        let mut depth = 0usize;
        for index in from..end {
            let code = self.code(index);
            if code.opens() {
                depth += 1;
            } else if code.closes() {
                depth = depth.checked_sub(1)?;
            } else if depth == 0 {
                if code.is(b'+') {
                    return (index > from).then_some(index);
                }
                let has_choice = matches!(
                    code,
                    word::IF | word::OR | word::AND | word::NOT | word::LAMBDA | word::FOR
                );
                if has_choice || code.is_any(b"?|<>;:") && !self.is_path(index) {
                    return None;
                }
            }
        }
        Some(end)
    }

    fn is_path(&self, index: usize) -> bool {
        self.language == Language::Rust
            && self.code(index).is(b':')
            && (self.code(index + 1).is(b':') || self.previous(index).is(b':'))
    }

    fn operand(&self, tokens: Range<usize>, pieces: &mut Vec<Piece>) -> Option<()> {
        if self.language == Language::Rust && self.code(tokens.start) == word::FORMAT {
            return self.format_macro(tokens, pieces);
        }
        if !self.code(tokens.start).is_string() {
            pieces.push(Piece::Value(self.bytes(&tokens)));
            return Some(());
        }
        let mut at = tokens.start;
        let mut literals = Vec::new();
        let first = pieces.len();
        while at < tokens.end {
            let code = self.code(at);
            if code == Code::PLACEHOLDER_OPEN {
                let close = self.close_of(at)?;
                let value = self.tokens[at].end()..self.tokens[close].start();
                pieces.push(Piece::Value(value));
                at = close + 1;
            } else if code.is_string() {
                self.string(at, pieces);
                literals.push(at);
                at += 1;
            } else {
                break;
            }
        }
        while at < tokens.end {
            let method = self.text(at + 1);
            if self.code(at).is(b'%') && self.language == Language::Python {
                let values = self.percent_values(at + 1..tokens.end);
                pieces.truncate(first);
                self.fill(&literals, &values, Placeholders::Percent, pieces);
                return Some(());
            }
            if !self.code(at).is(b'.') || !self.code(at + 2).is(b'(') {
                return None;
            }
            let close = self.close_of(at + 2)?;
            let inner = at + 3..close;
            if self.code(at + 1) == word::FORMAT && self.language == Language::Python {
                pieces.truncate(first);
                self.fill(&literals, &self.split(inner), Placeholders::Braces, pieces);
            } else if method == b"join" {
                pieces.push(Piece::Value(self.bytes(&inner)));
            } else if !SAME_TEXT.contains(&method) {
                return None;
            }
            at = close + 1;
        }
        Some(())
    }

    fn percent_values(&self, tokens: Range<usize>) -> Vec<Range<usize>> {
        let is_tuple =
            self.code(tokens.start).is(b'(') && self.close_of(tokens.start) == Some(tokens.end - 1);
        if is_tuple {
            self.split(tokens.start + 1..tokens.end - 1)
        } else {
            vec![tokens]
        }
    }

    fn format_macro(&self, tokens: Range<usize>, pieces: &mut Vec<Piece>) -> Option<()> {
        let open = tokens.start + 2;
        if !self.code(open - 1).is(b'!') || !self.code(open).is(b'(') {
            return None;
        }
        let mut values = self.split(open + 1..self.close_of(open)?);
        if values.is_empty() || !self.code(values[0].start).is_string() {
            return None;
        }
        let literal = values.remove(0).start;
        self.fill(&[literal], &values, Placeholders::Braces, pieces);
        Some(())
    }

    /// Adds one string, with the values that a JavaScript template holds.
    fn string(&self, index: usize, pieces: &mut Vec<Piece>) {
        let token = &self.tokens[index];
        let text = token.text(self.source);
        if self.language != Language::TypeScript || !text.starts_with(b"`") {
            pieces.push(Piece::Text(self.content(index)));
            return;
        }
        let mut start = 1;
        let mut at = 1;
        while at < text.len() {
            match text[at] {
                b'\\' => at += 2,
                b'$' if text.get(at + 1) == Some(&b'{') => {
                    let close = at + 2 + braces_end(&text[at + 2..]);
                    pieces.push(Piece::Text(token.start() + start..token.start() + at));
                    pieces.push(Piece::Value(token.start() + at + 2..token.start() + close));
                    start = (close + 1).min(text.len());
                    at = close + 1;
                }
                _ => at += 1,
            }
        }
        let end = (token.end() - 1).max(token.start() + start);
        pieces.push(Piece::Text(token.start() + start..end));
    }

    /// Puts values where the placeholders of a format string are.
    fn fill(
        &self,
        literals: &[usize],
        values: &[Range<usize>],
        style: Placeholders,
        pieces: &mut Vec<Piece>,
    ) {
        let mut next = 0;
        for &literal in literals {
            let content = self.content(literal);
            let text = &self.source[content.clone()];
            let mut start = 0;
            let mut at = 0;
            while let Some((from, to, name)) = style.find(text, at) {
                pieces.push(Piece::Text(content.start + start..content.start + from));
                let offset = content.start + name.start..content.start + name.end;
                let name = &text[name];
                let value = if name.is_empty() {
                    next += 1;
                    values.get(next - 1).map(|value| self.bytes(value))
                } else {
                    self.named_value(values, name).or(Some(offset))
                };
                pieces.push(Piece::Value(value.unwrap_or(0..0)));
                (start, at) = (to, to);
            }
            pieces.push(Piece::Text(content.start + start..content.end));
        }
    }

    fn named_value(&self, values: &[Range<usize>], name: &[u8]) -> Option<Range<usize>> {
        let digits = std::str::from_utf8(name).ok()?;
        if let Ok(position) = digits.parse::<usize>() {
            return values.get(position).map(|value| self.bytes(value));
        }
        values
            .iter()
            .find(|value| self.text(value.start) == name && self.code(value.start + 1).is(b'='))
            .map(|value| self.bytes(&(value.start + 2..value.end)))
    }
}

#[derive(Debug, Clone, Copy)]
enum Placeholders {
    Percent,
    Braces,
}

impl Placeholders {
    /// The next placeholder as its start, its end and the name inside it.
    fn find(self, text: &[u8], from: usize) -> Option<(usize, usize, Range<usize>)> {
        let mut at = from;
        while at < text.len() {
            let found = match (self, text[at]) {
                (Self::Percent, b'%') => percent(text, at),
                (Self::Braces, b'{') => braces(text, at),
                _ => {
                    at += 1;
                    continue;
                }
            };
            match found {
                Some((end, name)) => return Some((at, end, name)),
                None => at += 2,
            }
        }
        None
    }
}

fn percent(text: &[u8], start: usize) -> Option<(usize, Range<usize>)> {
    let mut at = start + 1;
    let mut name = at..at;
    if text.get(at) == Some(&b'(') {
        let length = text[at..]
            .iter()
            .take(LONGEST_NAME)
            .position(|&byte| byte == b')')?;
        name = at + 1..at + length;
        at += length + 1;
    }
    while text
        .get(at)
        .is_some_and(|byte| byte.is_ascii_digit() || b"-+ #.".contains(byte))
    {
        at += 1;
    }
    text.get(at)
        .is_some_and(u8::is_ascii_alphabetic)
        .then_some((at + 1, name))
}

fn braces(text: &[u8], start: usize) -> Option<(usize, Range<usize>)> {
    if text.get(start + 1) == Some(&b'{') {
        return None;
    }
    let length = text[start..]
        .iter()
        .take(LONGEST_NAME)
        .position(|&byte| byte == b'}')?;
    let inner = &text[start + 1..start + length];
    let name = inner
        .iter()
        .position(|byte| b":!".contains(byte))
        .unwrap_or(inner.len());
    Some((start + length + 1, start + 1..start + 1 + name))
}

fn braces_end(text: &[u8]) -> usize {
    let mut depth = 0usize;
    for (index, byte) in text.iter().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' if depth == 0 => return index,
            b'}' => depth -= 1,
            _ => {}
        }
    }
    text.len()
}
