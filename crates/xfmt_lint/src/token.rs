use xfmt_syntax::{Kind, Span};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenKind {
    Word,
    Symbol,
    String,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Token {
    start: u32,
    end: u32,
    pub(crate) kind: TokenKind,
}

impl Token {
    fn new(kind: TokenKind, start: usize, end: usize) -> Self {
        let narrow = |offset: usize| u32::try_from(offset).unwrap_or(u32::MAX);
        Self {
            start: narrow(start),
            end: narrow(end),
            kind,
        }
    }

    pub(crate) fn start(&self) -> usize {
        self.start as usize
    }

    pub(crate) fn end(&self) -> usize {
        self.end as usize
    }

    pub(crate) fn text<'a>(&self, source: &'a [u8]) -> &'a [u8] {
        &source[self.start()..self.end()]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Symbol,
}

static CLASSES: [Class; 256] = classes();

const fn classes() -> [Class; 256] {
    let mut classes = [Class::Symbol; 256];
    let mut index = 0;
    let mut byte = 0u8;
    while index < classes.len() {
        if byte.is_ascii_whitespace() {
            classes[index] = Class::Space;
        } else if byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80 {
            classes[index] = Class::Word;
        }
        index += 1;
        byte = byte.wrapping_add(1);
    }
    classes
}

pub(crate) fn tokenize(source: &[u8], spans: &[Span], tokens: &mut Vec<Token>) {
    tokens.clear();
    let mut at = 0;
    for span in spans {
        code(&source[..span.start], at, tokens);
        if span.kind == Kind::String {
            tokens.push(Token::new(TokenKind::String, span.start, span.end));
        }
        at = span.end;
    }
    code(source, at, tokens);
}

fn code(source: &[u8], from: usize, tokens: &mut Vec<Token>) {
    let class = |byte: &u8| CLASSES[usize::from(*byte)];
    let mut at = from;
    while let Some(byte) = source.get(at) {
        match class(byte) {
            Class::Space => at += 1,
            Class::Symbol => {
                tokens.push(Token::new(TokenKind::Symbol, at, at + 1));
                at += 1;
            }
            Class::Word => {
                let rest = &source[at..];
                let length = rest
                    .iter()
                    .take_while(|byte| class(byte) == Class::Word)
                    .count();
                tokens.push(Token::new(TokenKind::Word, at, at + length));
                at += length;
            }
        }
    }
}
