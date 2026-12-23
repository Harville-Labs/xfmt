use super::{
    MAX_DEPTH,
    atom::{Atoms, Gap, Role, Shape},
    lex::{Kind, Lexer, Token, is_space},
    words,
};

const MATH: &[&str] = &[
    "calc", "min", "max", "clamp", "round", "mod", "rem", "abs", "sign", "sin", "cos", "tan",
    "asin", "acos", "atan", "atan2", "pow", "sqrt", "hypot", "log", "exp",
];

/// What the brackets around a token are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bracket {
    Plain,
    /// The arguments of `calc` and the like, or brackets in them.
    Math,
    Url,
}

/// What a value belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Property {
    Plain,
    Custom,
    /// One that places something on a grid.
    Grid,
    /// One whose line breaks draw the grid.
    Tracks,
}

impl Property {
    pub(super) fn of(name: &[u8]) -> Self {
        let starts_with = |start: &[u8]| {
            name.get(..start.len())
                .is_some_and(|text| text.eq_ignore_ascii_case(start))
        };
        let has_tracks = name.eq_ignore_ascii_case(b"grid")
            || name.eq_ignore_ascii_case(b"grid-area")
            || starts_with(b"grid-template");
        if name.starts_with(b"--") {
            Self::Custom
        } else if has_tracks {
            Self::Tracks
        } else if starts_with(b"grid-") {
            Self::Grid
        } else {
            Self::Plain
        }
    }
}

#[derive(Default)]
pub(super) struct Values {
    /// Whether to lay out lists of names with a hyphen in front as Prettier does.
    pub(super) follows_oracle: bool,
    brackets: Vec<Bracket>,
}

/// Why a value stays as it is written.
pub(super) struct Verbatim;

impl Values {
    /// Reads a value into atoms and returns how to break it.
    pub(super) fn read(
        &mut self,
        mut lexer: Lexer,
        property: Property,
        atoms: &mut Atoms,
    ) -> Result<Shape, Verbatim> {
        self.brackets.clear();
        let source = lexer.source;
        let keeps_lines = property == Property::Tracks && source[lexer.at..].contains(&b'\n');
        let mut previous: Option<Token> = None;
        let (mut has_comma, mut has_several) = (false, false);
        while let Some(token) = lexer.next() {
            let gap = match previous {
                None => Gap::None,
                Some(last) => self.gap(last, token, property, source),
            };
            let is_outside = self.brackets.is_empty();
            let follows_comma = previous.is_some_and(|last| last.kind == Kind::Comma);
            if self.follows_oracle && is_outside && follows_comma && is_prefixed(token.text(source))
            {
                has_several = true;
            }
            if is_outside && let Some(last) = previous {
                has_comma |= token.kind == Kind::Comma;
                has_several |= !matches!(token.kind, Kind::Comma | Kind::Bang)
                    && last.kind != Kind::Comma
                    && !is_call(last, token);
            }
            let gap = match gap {
                Gap::Fill if is_outside && keeps_lines => {
                    if token.follows_newline {
                        Gap::Hard
                    } else {
                        Gap::Space
                    }
                }
                _ => gap,
            };
            self.push(token, previous, gap, source, atoms)?;
            previous = Some(token);
        }
        if !self.brackets.is_empty() {
            return Err(Verbatim);
        }
        Ok(if has_comma {
            if has_several && property != Property::Custom {
                Shape::Rows
            } else {
                Shape::Fill
            }
        } else if property == Property::Tracks {
            Shape::Grid
        } else {
            Shape::Continue
        })
    }

    fn push(
        &mut self,
        token: Token,
        previous: Option<Token>,
        gap: Gap,
        source: &[u8],
        atoms: &mut Atoms,
    ) -> Result<(), Verbatim> {
        let text = token.text(source);
        let role = match token.kind {
            Kind::Open => {
                if text == b"{" {
                    return Err(Verbatim);
                }
                if self.brackets.len() == MAX_DEPTH {
                    return Err(Verbatim);
                }
                self.brackets.push(self.bracket(token, previous, source));
                if text == b"[" || self.brackets.last() == Some(&Bracket::Url) {
                    Role::Text
                } else {
                    Role::Open
                }
            }
            Kind::Close => {
                let closed = self.brackets.pop().ok_or(Verbatim)?;
                if text == b"]" || closed == Bracket::Url {
                    Role::Text
                } else {
                    Role::Close
                }
            }
            Kind::Comma => Role::Comma,
            _ => Role::Text,
        };
        let is_attached = gap == Gap::None
            && previous.is_some_and(|last| {
                !matches!(
                    last.kind,
                    Kind::Open | Kind::Comma | Kind::Colon | Kind::Operator
                )
            });
        let is_plain = match token.kind {
            Kind::Number if is_attached => true,
            Kind::Number => {
                atoms.push_new(role, gap, |out| words::write_number(text, out));
                false
            }
            Kind::String => {
                atoms.push_new(role, gap, |out| words::write_string(text, out));
                false
            }
            Kind::Url => {
                atoms.push_new(role, gap, |out| words::write_url(text, out));
                false
            }
            Kind::Bang => {
                atoms.push_new(role, gap, |out| write_bang(text, out));
                false
            }
            Kind::Comment if text.contains(&b'\n') => return Err(Verbatim),
            Kind::Semicolon => return Err(Verbatim),
            Kind::Word => !words::is_shared_keyword(text),
            Kind::Hash => !words::is_color(text),
            _ => true,
        };
        if is_plain {
            atoms.push(role, gap, token.start, token.end, source);
        } else if matches!(token.kind, Kind::Word | Kind::Hash) {
            atoms.push_new(role, gap, |out| words::write_lowercase(text, out));
        }
        Ok(())
    }

    fn bracket(&self, open: Token, previous: Option<Token>, source: &[u8]) -> Bracket {
        let name = previous
            .filter(|name| is_call(*name, open))
            .map(|name| name.text(source));
        match name {
            Some(name) if name.eq_ignore_ascii_case(b"url") => Bracket::Url,
            Some(name) => {
                let is_math = MATH
                    .iter()
                    .any(|math| math.as_bytes().eq_ignore_ascii_case(name));
                if is_math {
                    Bracket::Math
                } else {
                    Bracket::Plain
                }
            }
            None => self.brackets.last().copied().unwrap_or(Bracket::Plain),
        }
    }

    fn gap(&self, last: Token, next: Token, property: Property, source: &[u8]) -> Gap {
        let as_written = if next.is_spaced { Gap::Fill } else { Gap::None };
        if next.kind == Kind::Comma || last.kind == Kind::Open || next.kind == Kind::Close {
            return Gap::None;
        }
        if last.kind == Kind::Comma || next.kind == Kind::Bang {
            return Gap::Fill;
        }
        let splits_word = source
            .get(next.end)
            .is_some_and(|&byte| !is_space(byte) && byte != b';');
        if next.kind == Kind::Comment && !splits_word {
            return Gap::Fill;
        }
        if next.kind == Kind::Comment || last.kind == Kind::Comment {
            return as_written;
        }
        let splits_word = source
            .get(next.end)
            .is_some_and(|&byte| !is_space(byte) && byte != b';');
        if next.kind == Kind::Comment && !splits_word {
            return Gap::Fill;
        }
        if next.kind == Kind::Comment || last.kind == Kind::Comment {
            return as_written;
        }
        let is_math = self.brackets.last() == Some(&Bracket::Math);
        let is_sum = |token: Token| {
            token.kind == Kind::Operator && matches!(token.text(source), b"+" | b"-")
        };
        let is_product = |token: Token| {
            token.kind == Kind::Operator && matches!(token.text(source), b"*" | b"/")
        };
        if is_math && (is_product(next) || (next.is_spaced && is_sum(next))) {
            return Gap::Space;
        }
        if is_math && is_product(last) {
            return Gap::Fill;
        }
        let is_slash = |token: Token| is_product(token) && token.text(source) == b"/";
        let is_placed = matches!(property, Property::Grid | Property::Tracks);
        if is_placed && (is_slash(last) || is_slash(next)) {
            return Gap::Fill;
        }
        let ends = matches!(last.kind, Kind::Close | Kind::String | Kind::Url);
        let starts = matches!(
            next.kind,
            Kind::Word | Kind::Number | Kind::String | Kind::Hash | Kind::Url
        );
        if ends && starts {
            return Gap::Fill;
        }
        as_written
    }
}

/// Whether an opening bracket belongs to the name before it.
fn is_call(name: Token, open: Token) -> bool {
    open.kind == Kind::Open && !open.is_spaced && name.kind == Kind::Word
}

fn is_prefixed(word: &[u8]) -> bool {
    matches!(word, [b'-', b'a'..=b'z', ..])
}

fn write_bang(text: &[u8], out: &mut Vec<u8>) {
    let name = text[1..].trim_ascii_start();
    out.push(b'!');
    if name.eq_ignore_ascii_case(b"important") {
        out.extend_from_slice(b"important");
    } else {
        out.extend_from_slice(name);
    }
}
