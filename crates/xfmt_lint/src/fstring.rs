use std::ops::Range;

use memchr::memchr2;

use crate::{code::Code, token::Tokens};

const MAX_DEPTH: usize = 8;

pub(crate) fn is_prefix(word: &[u8]) -> bool {
    match word {
        [one] => matches!(one | 0x20, b'r' | b'b' | b'u' | b'f' | b't'),
        [one, two] => matches!(
            (one | 0x20, two | 0x20),
            (b'r', b'b' | b'f' | b't') | (b'b' | b'f' | b't', b'r')
        ),
        _ => false,
    }
}

pub(crate) fn read(
    tokens: &mut Tokens,
    source: &[u8],
    range: Range<usize>,
    prefix_length: usize,
    depth: usize,
) {
    let prefix = &source[range.start..range.start + prefix_length];
    let has = |letter: u8| prefix.iter().any(|byte| byte | 0x20 == letter);
    if !has(b'f') && !has(b't') {
        tokens.push(Code::STRING, range.start, range.end);
        return;
    }
    let quoted = &source[range.start + prefix_length..range.end];
    let Some(&quote) = quoted.first() else {
        return;
    };
    let is_triple = quoted.len() >= 6 && quoted.starts_with(&[quote; 3]);
    let quote_length = if is_triple { 3 } else { 1 };
    let content_end = range
        .end
        .saturating_sub(quote_length)
        .max(range.start + prefix_length);
    let mut reader = Reader {
        tokens,
        source,
        end: content_end,
        depth,
    };
    let mut piece_start = range.start;
    let mut at = range.start + prefix_length + quote_length;
    while let Some(brace) = reader.next_brace(at, !has(b'r')) {
        reader.tokens.push(Code::F_STRING_PIECE, piece_start, brace);
        at = reader.placeholder(brace, 0);
        piece_start = at;
    }
    let code = if piece_start > range.start {
        Code::F_STRING_PIECE
    } else if has(b'f') {
        Code::F_STRING_WITHOUT_PLACEHOLDERS
    } else {
        Code::STRING
    };
    tokens.push(code, piece_start.min(range.end), range.end);
}

struct Reader<'a> {
    tokens: &'a mut Tokens,
    source: &'a [u8],
    end: usize,
    depth: usize,
}

impl Reader<'_> {
    fn byte(&self, at: usize) -> Option<u8> {
        self.source[..self.end].get(at).copied()
    }

    fn next_brace(&self, from: usize, has_named_characters: bool) -> Option<usize> {
        let mut at = from;
        loop {
            at += memchr2(b'{', b'\\', self.source[..self.end].get(at..)?)?;
            let next = self.byte(at + 1);
            if self.source[at] == b'\\' {
                let is_named = has_named_characters && next == Some(b'N');
                at += if is_named && self.byte(at + 2) == Some(b'{') {
                    3
                } else if next == Some(b'{') || !has_named_characters {
                    1
                } else {
                    2
                };
            } else if next == Some(b'{') {
                at += 2;
            } else {
                return Some(at);
            }
        }
    }

    fn placeholder(&mut self, open: usize, nesting: usize) -> usize {
        self.tokens.push(Code::PLACEHOLDER_OPEN, open, open + 1);
        let mut at = open + 1;
        let mut brackets = 0usize;
        while let Some(byte) = self.byte(at) {
            match byte {
                b'}' if brackets == 0 => break,
                b':' if brackets == 0 => break,
                b'!' if brackets == 0 && self.byte(at + 1) != Some(b'=') => break,
                b'=' if brackets == 0 && self.is_self_documenting(at) => at += 1,
                b'"' | b'\'' => at = self.string(at),
                _ if byte.is_ascii_whitespace() => at += 1,
                _ if byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80 => {
                    at = self.tokens.word(&self.source[..self.end], at);
                }
                _ => {
                    match byte {
                        b'(' | b'[' | b'{' => brackets += 1,
                        b')' | b']' | b'}' => brackets = brackets.saturating_sub(1),
                        _ => {}
                    }
                    at = self.tokens.symbol(&self.source[..self.end], at);
                }
            }
        }
        let close = at.min(self.end);
        self.tokens.push(Code::PLACEHOLDER_CLOSE, close, close);
        self.format_spec(close, nesting)
    }

    fn is_self_documenting(&self, at: usize) -> bool {
        let rest = self.source[at + 1..self.end].trim_ascii_start();
        matches!(rest.first(), Some(b'}' | b'!' | b':'))
    }

    fn format_spec(&mut self, from: usize, nesting: usize) -> usize {
        let mut at = from;
        while let Some(byte) = self.byte(at) {
            match byte {
                b'}' => return at + 1,
                b'{' if nesting < MAX_DEPTH => at = self.placeholder(at, nesting + 1),
                b'{' => {
                    self.tokens.has_unread_code = true;
                    at += 1;
                }
                _ => at += 1,
            }
        }
        self.end
    }

    fn string(&mut self, start: usize) -> usize {
        let end = string_end(&self.source[..self.end], start);
        let prefix = self
            .tokens
            .list
            .last()
            .filter(|word| word.end() == start && is_prefix(word.text(self.source)))
            .copied();
        let Some(prefix) = prefix else {
            self.tokens.push(Code::STRING, start, end);
            return end;
        };
        self.tokens.list.pop();
        if self.depth < MAX_DEPTH {
            let whole = prefix.start()..end;
            read(
                self.tokens,
                self.source,
                whole,
                start - prefix.start(),
                self.depth + 1,
            );
        } else {
            self.tokens.has_unread_code = true;
            self.tokens.push(Code::STRING, prefix.start(), end);
        }
        end
    }
}

fn string_end(source: &[u8], start: usize) -> usize {
    let quote = source[start];
    let is_triple = source[start..].starts_with(&[quote; 3]);
    let length = if is_triple { 3 } else { 1 };
    let mut at = start + length;
    while let Some(&byte) = source.get(at) {
        if byte == b'\\' {
            at += 2;
        } else if source[at..].starts_with(&[quote; 3][..length]) {
            return at + length;
        } else {
            at += 1;
        }
    }
    source.len()
}
