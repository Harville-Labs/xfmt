use memchr::memchr;
use xfmt_layout::{Doc, display_width};
use xfmt_syntax::Kind as SpanKind;

use super::{
    head::Head,
    lex::{CLASS, DIGIT, Lexer, QUOTE, Unit, WORD},
    strings,
    token::{Kind, MULTILINE, TRIPLE, Token},
};
use crate::Unformattable;

const MAX_DEPTH: usize = 200;

impl Lexer<'_> {
    fn push(&mut self, unit: &mut Unit, kind: Kind, start: usize, end: usize) {
        self.at = end;
        unit.tokens.push(Token {
            kind,
            flags: 0,
            space: false,
            scratch: false,
            start: start as u32,
            end: end as u32,
            text_start: start as u32,
            text_end: end as u32,
            width: (end - start) as u32,
            pair: 0,
        });
    }

    pub(super) fn word(&mut self, unit: &mut Unit, doc: &mut Doc) -> Result<(), Unformattable> {
        let start = self.at;
        let length = self.source[start..]
            .iter()
            .position(|&byte| !matches!(CLASS[usize::from(byte)], WORD | DIGIT))
            .unwrap_or(self.source.len() - start);
        let end = start + length;
        let word = &self.source[start..end];
        if length <= 2 && CLASS[usize::from(self.byte(end))] == QUOTE {
            self.at = end;
            return self.string(unit, doc, start);
        }
        let kind = keyword(word);
        self.push(unit, kind, start, end);
        if unit.tokens.len() == 1 {
            unit.head = Head::of(word);
        } else if unit.tokens.len() == 2 && unit.head == Head::Async {
            unit.head = Head::of(word);
        }
        if kind == Kind::Name && !word.is_ascii() {
            let last = unit.tokens.len() - 1;
            unit.tokens[last].width = display_width(word) as u32;
        }
        Ok(())
    }

    pub(super) fn number(&mut self, unit: &mut Unit, doc: &mut Doc) {
        let start = self.at;
        let mut end = start + 1;
        loop {
            let byte = self.byte(end);
            let sign = matches!(byte, b'+' | b'-')
                && matches!(self.source[end - 1], b'e' | b'E')
                && !matches!(self.byte(start + 1), b'x' | b'X');
            if matches!(CLASS[usize::from(byte)], WORD | DIGIT) || byte == b'.' || sign {
                end += 1;
            } else {
                break;
            }
        }
        self.push(unit, Kind::Number, start, end);
        let text = &self.source[start..end];
        let ends_in_dot = text[text.len() - 1] == b'.';
        if text[0] == b'.' || ends_in_dot || text.iter().any(u8::is_ascii_alphabetic) {
            strings::normalize_number(text, unit, doc);
        }
    }

    pub(super) fn string(
        &mut self,
        unit: &mut Unit,
        doc: &mut Doc,
        start: usize,
    ) -> Result<(), Unformattable> {
        let quote = self.at;
        let Some(first) = self.span_at(quote) else {
            return self.fail(quote, "a string starts where none was expected");
        };
        let end = first.end;
        if let [next, after, ..] = self.spans
            && next.start == end
            && next.kind != SpanKind::String
            && after.start == next.end
        {
            return self.fail(next.start, "a comment is inside an f-string");
        }
        let text = &self.source[quote..end];
        let triple = text.len() >= 6 && text[1] == text[0] && text[2] == text[0];
        let marks = if triple { 3 } else { 1 };
        if text.len() < 2 * marks || text[text.len() - marks..].iter().any(|&b| b != text[0]) {
            return self.fail(quote, "this string is never closed");
        }
        self.push(unit, Kind::String, start, end);
        let last = unit.tokens.len() - 1;
        let token = &mut unit.tokens[last];
        if triple {
            token.flags |= TRIPLE;
        }
        strings::normalize(self.source, quote - start, marks, token, doc)?;
        let bytes = doc.bytes(self.source, token.text());
        if memchr(b'\n', bytes).is_some() {
            token.flags |= MULTILINE;
        } else {
            token.width = display_width(bytes) as u32;
        }
        Ok(())
    }

    pub(super) fn operator(&mut self, unit: &mut Unit, byte: u8) -> Result<(), Unformattable> {
        let start = self.at;
        let second = self.byte(start + 1);
        let third = self.byte(start + 2);
        let (kind, length) = match (byte, second, third) {
            (b'(', ..) => (Kind::OpenParen, 1),
            (b'[', ..) => (Kind::OpenBracket, 1),
            (b'{', ..) => (Kind::OpenBrace, 1),
            (b')', ..) => (Kind::CloseParen, 1),
            (b']', ..) => (Kind::CloseBracket, 1),
            (b'}', ..) => (Kind::CloseBrace, 1),
            (b',', ..) => (Kind::Comma, 1),
            (b':', b'=', _) => (Kind::Walrus, 2),
            (b':', ..) => (Kind::Colon, 1),
            (b'.', b'.', b'.') => (Kind::Ellipsis, 3),
            (b'.', ..) => (Kind::Dot, 1),
            (b'=', b'=', _) | (b'!' | b'<' | b'>', b'=', _) => (Kind::Compare, 2),
            (b'=', ..) => (Kind::Assign, 1),
            (b'-', b'>', _) => (Kind::Arrow, 2),
            (b'*', b'*', b'=') | (b'/', b'/', b'=') | (b'<', b'<', b'=') | (b'>', b'>', b'=') => {
                (Kind::AugmentedAssign, 3)
            }
            (b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^' | b'@', b'=', _) => {
                (Kind::AugmentedAssign, 2)
            }
            (b'*', b'*', _) => (Kind::DoubleStar, 2),
            (b'*', ..) => (Kind::Star, 1),
            (b'/', b'/', _) => (Kind::DoubleSlash, 2),
            (b'/', ..) => (Kind::Slash, 1),
            (b'<', b'<', _) | (b'>', b'>', _) => (Kind::Shift, 2),
            (b'<' | b'>', ..) => (Kind::Compare, 1),
            (b'+', ..) => (Kind::Plus, 1),
            (b'-', ..) => (Kind::Minus, 1),
            (b'~', ..) => (Kind::Tilde, 1),
            (b'%', ..) => (Kind::Percent, 1),
            (b'&', ..) => (Kind::Ampersand, 1),
            (b'|', ..) => (Kind::Pipe, 1),
            (b'^', ..) => (Kind::Caret, 1),
            (b'@', ..) => (Kind::At, 1),
            _ => return self.fail(start, "this character is not valid Python here"),
        };
        if unit.tokens.is_empty() && kind == Kind::At {
            unit.head = Head::Decorator;
        }
        let index = unit.tokens.len() as u32;
        self.push(unit, kind, start, start + length);
        if kind.opens() {
            if self.opens.len() >= MAX_DEPTH {
                return self.fail(start, "brackets are nested too deeply");
            }
            self.opens.push(index);
        } else if kind.closes() {
            let Some(open) = self.opens.pop() else {
                return self.fail(start, "this bracket closes nothing");
            };
            let opened = unit.tokens[open as usize].kind;
            let matches = matches!(
                (opened, kind),
                (Kind::OpenParen, Kind::CloseParen)
                    | (Kind::OpenBracket, Kind::CloseBracket)
                    | (Kind::OpenBrace, Kind::CloseBrace)
            );
            if !matches {
                return self.fail(start, "this bracket closes a different kind of bracket");
            }
            unit.tokens[open as usize].pair = index;
            unit.tokens[index as usize].pair = open;
        }
        Ok(())
    }
}

fn keyword(word: &[u8]) -> Kind {
    match word {
        b"and" => Kind::And,
        b"or" => Kind::Or,
        b"not" => Kind::Not,
        b"in" => Kind::In,
        b"is" => Kind::Is,
        b"if" => Kind::If,
        b"else" => Kind::Else,
        b"for" => Kind::For,
        b"as" => Kind::As,
        b"from" => Kind::From,
        b"import" => Kind::Import,
        b"lambda" => Kind::Lambda,
        b"yield" => Kind::Yield,
        b"await" => Kind::Await,
        b"async" => Kind::Async,
        b"elif" | b"while" | b"with" | b"def" | b"class" | b"return" | b"raise" | b"assert"
        | b"del" | b"global" | b"nonlocal" | b"pass" | b"break" | b"continue" | b"try"
        | b"except" | b"finally" => Kind::Keyword,
        _ => Kind::Name,
    }
}
