//! Code patterns, in which `...` stands for anything.

use memchr::memmem::{Finder, find};
use xfmt_syntax::{Scanner, Syntax};

use super::quoted::Quoted;
use crate::{
    code::Code,
    summary::{name_hash, names_in},
    token::{Token, Tokens},
};

const LONGEST: usize = 1000;
const ANYTHING: &str = "...";

#[derive(Debug)]
pub(super) enum Piece {
    /// A name, a number or a symbol.
    Exact(Box<[u8]>),
    /// A string, by the texts around each `...` in it.
    Text(Texts),
    /// Brackets and everything between them.
    Group(u8, Sequence),
}

#[derive(Debug)]
pub(super) struct Texts {
    pub(super) prefix: Box<[u8]>,
    pub(super) is_template: bool,
    pub(super) parts: Vec<Box<[u8]>>,
}

/// Parts of a pattern with anything between them.
#[derive(Debug, Default)]
pub(super) struct Sequence {
    pub(super) segments: Vec<Segment>,
    /// Whether anything can come before the first segment.
    pub(super) is_open_before: bool,
    /// Whether anything can come after the last segment.
    pub(super) is_open_after: bool,
}

#[derive(Debug, Default)]
pub(super) struct Segment {
    pub(super) pieces: Vec<Piece>,
    /// Whether it has to start a member of a list, because the pattern has `..., ` before it.
    pub(super) starts_member: bool,
    /// Whether it has to end a member of a list, because the pattern has `, ...` after it.
    pub(super) ends_member: bool,
}

#[derive(Debug)]
struct Need {
    text: Finder<'static>,
    /// How a summary writes it, if it is a name.
    name: Option<u32>,
}

impl Need {
    fn new(text: &[u8]) -> Self {
        let is_name = names_in(text).eq([text]);
        Self {
            text: Finder::new(text).into_owned(),
            name: is_name.then(|| name_hash(text)),
        }
    }
}

#[derive(Debug)]
pub(super) struct Pattern {
    pub(super) sequence: Sequence,
    /// Whether it starts by calling a name, which then isn't a method or a definition.
    pub(super) calls_name: bool,
    /// Every name and symbol that code has to have to match, the longest first.
    needs: Vec<Need>,
}

impl Pattern {
    pub(super) fn read(
        text: &str,
        syntax: &'static Syntax,
        scanner: &Scanner,
        tokens: &mut Tokens,
    ) -> Result<Self, String> {
        if text.len() > LONGEST {
            return Err(format!("is longer than {LONGEST} characters"));
        }
        if text.contains("....") {
            return Err("has more than three dots in a row. Put a space next to `...`".to_owned());
        }
        let source = text.as_bytes();
        let mut spans = Vec::new();
        scanner.scan(source, |span| spans.push(span));
        if spans
            .iter()
            .any(|span| span.kind != xfmt_syntax::Kind::String)
        {
            return Err("has a comment, and checks don't read comments".to_owned());
        }
        tokens.read(syntax, source, &spans);
        let mut reader = Reader {
            source,
            tokens: &tokens.list,
            at: 0,
        };
        let mut sequence = reader.sequence(None)?;
        if sequence.is_open_before {
            return Err(
                "starts with `...`. Delete that, because any code can come first".to_owned(),
            );
        }
        sequence.is_open_after = false;
        let first = sequence
            .segments
            .first()
            .map(|first| first.pieces.as_slice());
        let calls_name = matches!(first, Some([Piece::Exact(name), Piece::Group(b'(', _), ..])
            if name.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_'));
        let mut texts = Vec::new();
        collect(&sequence, &mut texts);
        texts.sort_unstable_by_key(|text| (std::cmp::Reverse(text.len()), *text));
        texts.dedup();
        if sequence.segments.is_empty() {
            return Err("has no code in it".to_owned());
        }
        Ok(Self {
            needs: texts.into_iter().map(Need::new).collect(),
            calls_name,
            sequence,
        })
    }

    /// The name that it starts with.
    pub(super) fn first_name(&self) -> Option<&[u8]> {
        match self.sequence.segments.first()?.pieces.first()? {
            Piece::Exact(text) if names_in(text).eq([&**text]) => Some(text),
            _ => None,
        }
    }

    /// Whether a text has every part of the pattern somewhere, given the names that are in it.
    pub(super) fn can_be_in(&self, source: &[u8], names: Option<&[u32]>) -> bool {
        self.needs.iter().all(|need| match (need.name, names) {
            (Some(name), Some(names)) => names.contains(&name),
            (None, Some(_)) => true,
            (_, None) => need.text.find(source).is_some(),
        })
    }
}

/// Collects the names and symbols in a pattern. Its strings aren't among them, because code can
/// write one string in several pieces.
fn collect<'a>(sequence: &'a Sequence, texts: &mut Vec<&'a [u8]>) {
    for piece in sequence.segments.iter().flat_map(|segment| &segment.pieces) {
        match piece {
            Piece::Exact(text) => texts.push(text),
            Piece::Text(_) => {}
            Piece::Group(_, inner) => collect(inner, texts),
        }
    }
}

struct Reader<'a> {
    source: &'a [u8],
    tokens: &'a [Token],
    at: usize,
}

impl Reader<'_> {
    /// Reads up to the bracket that closes the sequence, or to the end of the pattern.
    fn sequence(&mut self, close: Option<u8>) -> Result<Sequence, String> {
        let mut sequence = Sequence::default();
        let mut segment = Segment::default();
        let mut is_after_anything = false;
        while let Some(token) = self.tokens.get(self.at) {
            let code = token.code();
            if self.is_anything() {
                self.at += 3;
                if segment.pieces.is_empty() {
                    sequence.is_open_before |= sequence.segments.is_empty();
                } else {
                    segment.ends_member = close.is_some() && drop_comma(&mut segment);
                    sequence.segments.push(std::mem::take(&mut segment));
                }
                is_after_anything = true;
                if close.is_some() && self.code().is(b',') {
                    self.at += 1;
                    segment.starts_member = true;
                }
                continue;
            }
            if code.closes() {
                if !close.is_some_and(|close| code.is(close)) {
                    return Err(unbalanced());
                }
                drop_comma(&mut segment);
                break;
            }
            is_after_anything = false;
            let piece = self.piece(code)?;
            segment.pieces.push(piece);
        }
        if close.is_some() && self.at >= self.tokens.len() {
            return Err(unbalanced());
        }
        sequence.is_open_after = is_after_anything;
        if !segment.pieces.is_empty() {
            sequence.segments.push(segment);
        }
        Ok(sequence)
    }

    fn code(&self) -> Code {
        self.tokens.get(self.at).map_or(Code::NONE, Token::code)
    }

    fn is_anything(&self) -> bool {
        let dots = self.tokens.get(self.at..self.at + ANYTHING.len());
        dots.is_some_and(|dots| {
            dots.iter().all(|dot| dot.code().is(b'.'))
                && dots[2].end() - dots[0].start() == ANYTHING.len()
        })
    }

    fn piece(&mut self, code: Code) -> Result<Piece, String> {
        let start = self.at;
        let text = self.tokens[start].text(self.source);
        self.at += 1;
        if code.opens() {
            let (open, close) = match text {
                b"(" => (b'(', b')'),
                b"[" => (b'[', b']'),
                _ => (b'{', b'}'),
            };
            let inner = self.sequence(Some(close))?;
            self.at += 1;
            return Ok(Piece::Group(open, inner));
        }
        if code == Code::F_STRING_PIECE {
            return Err("has a placeholder in a string. Write `...` in its place".to_owned());
        }
        let Some(quoted) = code.is_string().then(|| Quoted::read(text)).flatten() else {
            return Ok(Piece::Exact(text.into()));
        };
        Ok(Piece::Text(Texts {
            prefix: quoted.prefix.to_ascii_lowercase().into(),
            is_template: quoted.is_template,
            parts: split(quoted.content),
        }))
    }
}

fn drop_comma(segment: &mut Segment) -> bool {
    let is_comma = |piece: &mut Piece| matches!(piece, Piece::Exact(text) if **text == *b",");
    segment.pieces.pop_if(is_comma).is_some()
}

fn split(mut content: &[u8]) -> Vec<Box<[u8]>> {
    let mut parts = Vec::new();
    while let Some(at) = find(content, ANYTHING.as_bytes()) {
        parts.push(content[..at].into());
        content = &content[at + ANYTHING.len()..];
    }
    parts.push(content.into());
    parts
}

fn unbalanced() -> String {
    "has a bracket without its partner. Write both, such as `print(...)`".to_owned()
}
